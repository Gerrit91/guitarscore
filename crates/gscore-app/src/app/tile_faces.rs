//! What palette tiles show: engraved music-font glyphs where Bravura has the sign, bold
//! or bold-italic lettering for text marks (as printed scores write them), and a few
//! signs drawn with filled shapes where the font has none.

use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontFamily, FontId, Painter, Pos2, Rect, Shape, Stroke, vec2};

use crate::fonts::{BOLD, MUSIC};

/// A fade's two curved lines, from its closed end at `tip` to the open one `length` right
/// of it (left when negative), shaped like the score's.
fn fade_horn(painter: &Painter, tip: Pos2, length: f32, ink: Color32) {
    const HALF_OPENING: f32 = 7.5;
    for side in [-1.0, 1.0] {
        let at = |along: f32, out: f32| tip + vec2(length * along, side * out * HALF_OPENING);
        painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
            [at(0.0, 0.0), at(0.5, 0.1), at(0.85, 0.4), at(1.0, 1.0)],
            false,
            Color32::TRANSPARENT,
            Stroke::new(1.6, ink),
        ));
    }
}

/// What a tile shows.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Face<'a> {
    /// A SMuFL glyph: its code point, font size and how far below the tile's center its
    /// baseline sits (notes with stems sit low, a whole note in the middle).
    Glyph {
        text: &'a str,
        size: f32,
        baseline: f32,
    },
    /// A short abbreviation in bold ("P.M.", "A.H.").
    Text(&'a str),
    /// A short abbreviation whose tile opens a dialog.
    TextMore(&'a str),
    /// A word in bold italic, as a score writes it ("tap", "let ring" on two lines).
    Word(&'a str),
    /// A fingering sign in large bold italic ("1", "m"), for the fingering windows.
    Finger(&'a str),
    /// A small chord diagram (its tile opens the chord diagram dialog).
    ChordGrid,
    /// An octave sign as the score writes it: the number, then the raised suffix ("8" and
    /// "va").
    Octave { number: &'a str, suffix: &'a str },
    /// A tuplet bracket around its number in the music font's tuplet digits ("3",
    /// "5:4"), or around italic letters ("n:m") when `letters`. `more` adds the corner
    /// triangle of a tile that opens a dialog.
    TupletBracket {
        text: &'a str,
        letters: bool,
        more: bool,
    },
    /// One staff.
    SingleStaff,
    /// Two staves joined by a brace.
    GrandStaff,
    /// A tie: an engraved arc under two noteheads.
    Tie,
    /// A whole beat tied: two stacked noteheads on each side under one arc.
    BeatTie,
    /// A note moved to the string above or below it: two strings, a dot and an arrow.
    ToString {
        /// To the higher string.
        higher: bool,
    },
    /// A sign of the toolbar's set.
    Icon(super::icons::Icon),
    /// Notes in another voice: the numbers of two voices and an arrow from the first to
    /// the second, or one each way.
    ToVoice {
        /// The two are swapped.
        swap: bool,
    },
    /// Text above a beat: a "T" under a line.
    BeatText,
    /// A slur over a short line (a beat-level legato run).
    Slur,
    /// A hammer-on or pull-off: an "H" under a slur.
    Hammer,
    /// A bend whose tile opens the bend editor.
    BendMore,
    /// A whammy dip whose tile opens the whammy editor.
    WhammyMore,
    /// A crescendo: a long straight wedge opening to the right.
    Crescendo,
    /// A decrescendo: the wedge closing.
    Decrescendo,
    /// A note's fade-in: a short wedge with curved lines, unlike the hairpins.
    FadeIn,
    /// A note's fade-out.
    FadeOut,
    /// A note's volume swell, in and out again.
    VolumeSwell,
    /// Text inside a circle ("T", "6"): the left-hand tap and the string number.
    CircledText(&'a str),
    /// A dead slapped beat: a large cross.
    DeadSlap,
    /// An arpeggio: a wavy vertical line with an arrowhead, up for a roll down and down
    /// for a roll up (as Guitar Pro writes them).
    Arpeggio { up: bool },
    /// A pick slide: an "x" and the scrape's wiggle, slanting down or up with the slide.
    PickSlide { down: bool },
    /// A music glyph with the corner triangle of a tile that opens a dialog.
    GlyphMore {
        text: &'a str,
        size: f32,
        baseline: f32,
    },
    /// A slide: a line from `from` to `to`, each -1 (low), 0 (the note) or 1 (high), with
    /// a dot for the note at the end that is 0.
    Slide { from: i8, to: i8 },
    /// A slide from one note to the next: a dot at each end, a slur over it for a legato
    /// slide.
    SlideTo { legato: bool },
    /// A line break: a line that turns down into the next system.
    Break,
    /// Bars on a line: short barlines over a baseline.
    Bars,
    /// A tempo mark: a quarter note followed by "=".
    Tempo,
    /// A time signature: 4 over 4.
    TimeSig,
    /// A key signature: three sharps.
    KeySig,
    /// A section (rehearsal) mark: a framed "A".
    Section,
    /// A start repeat sign.
    RepeatStart,
    /// An end repeat sign.
    RepeatEnd,
    /// A double barline.
    DoubleBar,
    /// An alternative-ending bracket with "1.".
    Endings,
    /// A swing feel: a quarter and an eighth under a triplet bracket.
    Swing,
    /// A fermata.
    Fermata,
    /// Free time: a dashed barline (no strict meter or metronome).
    FreeTime,
    /// A one-bar repetition: a slash between two dots.
    SimileSingle,
    /// A two-bar repetition: two slashes between two dots.
    SimileDouble,
    /// A golpe over the staff (with a finger) or under it (with the thumb).
    Golpe { below: bool },
    /// A note on its highlight's color; without one, the sign to remove it.
    Highlight(Option<gscore_model::Highlight>),
    /// A painter's palette: the highlight colors.
    Palette,
    /// A sharp and a flat with a line between them: the same note written another way.
    Enharmonic,
    /// A slash on the staff's middle lines, as rhythm slashes are written.
    Slash,
    /// A note whose stem points up or down, with an arrow beside it.
    Stem { up: bool },
    /// Two notes under one beam (`joined`), under none, or with the first of two only.
    Beam(BeamFace),
    /// The design mode: two guides with a drag handle above the first.
    Design,
}

/// What a beam tile shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BeamFace {
    Joined,
    Split,
    /// Joined by the first of two beams only.
    Outer,
}

/// The music font at `size`.
pub(super) fn music(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(MUSIC.into()))
}

/// The bold text font at `size`.
fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

/// Paints a music-font glyph with its ink centered across `at` and its baseline (not its
/// box) at `at`'s height. Centering the ink, not the advance, keeps slanted signs (the
/// italic dynamics) in the middle like upright ones.
pub(crate) fn music_glyph(painter: &Painter, at: Pos2, text: &str, size: f32, ink: Color32) {
    let galley = painter.layout_no_wrap(text.to_owned(), music(size), ink);
    let baseline = galley
        .rows
        .first()
        .and_then(|row| row.row.glyphs.first().map(|glyph| row.pos.y + glyph.pos.y))
        .unwrap_or(0.0);
    let middle = if galley.mesh_bounds.is_positive() {
        galley.mesh_bounds.center().x
    } else {
        galley.size().x / 2.0
    };
    painter.galley(egui::pos2(at.x - middle, at.y - baseline), galley, ink);
}

/// Paints bold text centered on `at`, slanted when `italic`; several lines stack.
pub(crate) fn lettering(
    painter: &Painter,
    at: Pos2,
    text: &str,
    size: f32,
    italic: bool,
    ink: Color32,
) {
    let mut job = LayoutJob::default();
    job.append(
        text,
        0.0,
        TextFormat {
            font_id: bold(size),
            color: ink,
            italics: italic,
            line_height: Some(size * 0.95),
            ..Default::default()
        },
    );
    job.halign = egui::Align::Center;
    let galley = painter.layout_job(job);
    let size = galley.size();
    painter.galley(at - vec2(0.0, size.y / 2.0), galley, ink);
}

/// Points of a filled crescent (an engraved tie or slur) from `left` to `right`, bulging
/// by `rise` (negative: upwards) and `thick` at its middle.
fn crescent(left: Pos2, right: Pos2, rise: f32, thick: f32) -> Vec<Pos2> {
    const STEPS: usize = 16;
    let point = |t: f32, bulge: f32| {
        let x = left.x + (right.x - left.x) * t;
        let y = left.y + (right.y - left.y) * t + bulge * 4.0 * t * (1.0 - t);
        egui::pos2(x, y)
    };
    let outer = (0..=STEPS).map(|step| point(step as f32 / STEPS as f32, rise));
    let inner = (0..=STEPS)
        .rev()
        .map(|step| point(step as f32 / STEPS as f32, rise - thick * rise.signum()));
    outer.chain(inner).collect()
}

/// Fills a crescent (not convex, so as a triangle fan of its two edges).
fn fill_crescent(painter: &Painter, points: &[Pos2], ink: Color32) {
    let half = points.len() / 2;
    let mut mesh = egui::Mesh::default();
    for &point in points {
        mesh.colored_vertex(point, ink);
    }
    for i in 0..half.saturating_sub(1) {
        let (a, b) = (i as u32, (i + 1) as u32);
        let (c, d) = ((points.len() - 1 - i) as u32, (points.len() - 2 - i) as u32);
        mesh.add_triangle(a, b, c);
        mesh.add_triangle(b, d, c);
    }
    painter.add(Shape::mesh(mesh));
}

/// Paints `face` into the tile `rect` with `ink`.
pub(super) fn paint_face(painter: &Painter, rect: Rect, face: Face<'_>, ink: Color32) {
    let c = rect.center();
    let at = |dx: f32, dy: f32| egui::pos2(c.x + dx, c.y + dy);
    match face {
        Face::Glyph {
            text,
            size,
            baseline,
        } => music_glyph(painter, at(0.0, baseline), text, size, ink),
        Face::Text(text) => lettering(painter, c, text, 10.5, false, ink),
        Face::TextMore(text) => {
            lettering(painter, c, text, 10.5, false, ink);
            more_corner(painter, rect, ink);
        }
        Face::Word(text) => {
            let size = if text.contains('\n') || text.chars().count() > 4 {
                9.5
            } else {
                10.0
            };
            // The slant leans the ink to the right of the layout box.
            lettering(painter, at(-0.5, 0.0), text, size, true, ink);
        }
        Face::Finger(text) => lettering(painter, at(-0.5, 0.0), text, 17.0, true, ink),
        Face::Octave { number, suffix } => {
            let mut job = LayoutJob::default();
            // The small suffix aligned to the top of the line reads as raised.
            let format = |size: f32, valign: egui::Align| TextFormat {
                font_id: bold(size),
                color: ink,
                italics: true,
                valign,
                ..TextFormat::default()
            };
            job.append(number, 0.0, format(10.0, egui::Align::BOTTOM));
            job.append(suffix, 0.0, format(6.5, egui::Align::TOP));
            let galley = painter.layout_job(job);
            let size = galley.size();
            // The slant leans the ink to the right of the layout box.
            painter.galley(c - size / 2.0 - vec2(0.4, 0.0), galley, ink);
        }
        Face::TupletBracket {
            text,
            letters,
            more,
        } => tuplet_bracket(painter, rect, text, letters, ink, more),
        Face::SingleStaff => {
            let line = Stroke::new(1.0, ink);
            for y in [-4.0, -2.0, 0.0, 2.0, 4.0] {
                painter.line_segment([at(-8.0, y), at(8.0, y)], line);
            }
            painter.line_segment([at(-8.0, -4.5), at(-8.0, 4.5)], line);
        }
        Face::GrandStaff => {
            music_glyph(painter, at(-10.0, 9.0), "\u{E000}", 18.0, ink);
            let line = Stroke::new(1.0, ink);
            for top in [-9.0, 3.0] {
                for number in 0..4_u8 {
                    let y = f32::from(number).mul_add(2.0, top);
                    painter.line_segment([at(-6.0, y), at(9.0, y)], line);
                }
            }
            painter.line_segment([at(-6.0, -9.5), at(-6.0, 9.5)], line);
        }
        Face::Tie => {
            for dx in [-5.0, 6.0] {
                music_glyph(painter, at(dx, 3.0), "\u{ECA5}", 19.0, ink);
            }
            let points = crescent(at(-8.0, 7.0), at(8.0, 7.0), 4.0, 1.6);
            fill_crescent(painter, &points, ink);
        }
        Face::BeatTie => {
            // Two chords, each a pair of stacked heads, joined by one tie.
            for dx in [-6.0, 7.0] {
                for dy in [-3.0, 5.0] {
                    music_glyph(painter, at(dx, dy), "\u{ECA5}", 16.0, ink);
                }
            }
            let points = crescent(at(-7.0, 10.0), at(8.0, 10.0), 4.0, 1.4);
            fill_crescent(painter, &points, ink);
        }
        Face::ToString { higher } => {
            let up = if higher { 1.0 } else { -1.0 };
            for dy in [-7.0, 7.0] {
                painter.line_segment([at(-10.0, dy), at(10.0, dy)], Stroke::new(1.0, ink));
            }
            painter.circle_filled(at(0.0, 7.0 * up), 3.2, ink);
            painter.line_segment(
                [at(0.0, 7.0 * up), at(0.0, -2.0 * up)],
                Stroke::new(1.5, ink),
            );
            let head = vec![at(0.0, -6.0 * up), at(-3.8, -up), at(3.8, -up)];
            painter.add(Shape::convex_polygon(head, ink, Stroke::NONE));
        }
        Face::Icon(icon) => {
            let room = Rect::from_center_size(rect.center(), vec2(18.0, 18.0));
            super::icons::paint(painter, room, ink, icon);
        }
        Face::ToVoice { swap } => {
            lettering(painter, at(-8.0, 0.0), "1", 12.0, false, ink);
            lettering(painter, at(8.0, 0.0), "2", 12.0, false, ink);
            let line = Stroke::new(1.5, ink);
            let arrow = |dy: f32, right: f32| {
                painter.line_segment([at(-3.5, dy), at(3.5, dy)], line);
                for side in [-2.5, 2.5] {
                    let tip = at(3.5 * right, dy);
                    painter.line_segment([tip, at(1.0 * right, dy + side)], line);
                }
            };
            if swap {
                arrow(-3.5, 1.0);
                arrow(3.5, -1.0);
            } else {
                arrow(0.0, 1.0);
            }
        }
        Face::BeatText => {
            painter.line_segment([at(-8.0, -9.0), at(8.0, -9.0)], Stroke::new(1.5, ink));
            lettering(painter, at(0.0, 2.0), "T", 16.0, false, ink);
        }
        Face::Slur => {
            let points = crescent(at(-9.0, 5.0), at(9.0, 5.0), -10.0, 2.0);
            fill_crescent(painter, &points, ink);
        }
        Face::Hammer => {
            let points = crescent(at(-8.0, -6.0), at(8.0, -6.0), -5.0, 1.5);
            fill_crescent(painter, &points, ink);
            lettering(painter, at(0.0, 4.0), "H", 12.0, false, ink);
        }
        Face::BendMore => {
            paint_bend(painter, rect, ink);
            more_corner(painter, rect, ink);
        }
        Face::WhammyMore => {
            paint_whammy(painter, rect, ink);
            more_corner(painter, rect, ink);
        }
        Face::ChordGrid => {
            // Five strings of a short grid with a thick nut and three fingers, like the
            // diagram the score draws (a C shape), and the dialog corner.
            let thin = Stroke::new(1.0, ink);
            let (left, top, gap, fret) = (-8.0, -8.0, 4.0, 4.5);
            for string in 0..5 {
                let x = left + string as f32 * gap;
                painter.line_segment([at(x, top), at(x, top + 3.0 * fret)], thin);
            }
            painter.line_segment(
                [at(left, top), at(left + 4.0 * gap, top)],
                Stroke::new(2.2, ink),
            );
            for row in 1..=3 {
                let y = top + row as f32 * fret;
                painter.line_segment([at(left, y), at(left + 4.0 * gap, y)], thin);
            }
            for (string, row) in [(1.0, 2.5), (2.0, 1.5), (4.0, 0.5)] {
                painter.circle_filled(at(left + string * gap, top + row * fret), 1.9, ink);
            }
            more_corner(painter, rect, ink);
        }
        Face::Crescendo | Face::Decrescendo => {
            let side = if matches!(face, Face::Crescendo) {
                1.0
            } else {
                -1.0
            };
            for y in [-4.5, 4.5] {
                painter.line_segment(
                    [at(-11.5 * side, 0.0), at(11.5 * side, y)],
                    Stroke::new(1.6, ink),
                );
            }
        }
        Face::FadeIn => fade_horn(painter, at(-8.0, 0.0), 16.0, ink),
        Face::FadeOut => fade_horn(painter, at(8.0, 0.0), -16.0, ink),
        Face::VolumeSwell => {
            fade_horn(painter, at(-11.0, 0.0), 11.0, ink);
            fade_horn(painter, at(11.0, 0.0), -11.0, ink);
        }
        Face::CircledText(text) => {
            painter.circle_stroke(c, 9.5, Stroke::new(1.4, ink));
            lettering(painter, c, text, 12.0, false, ink);
        }
        Face::Highlight(color) => {
            let area = Rect::from_center_size(c, vec2(19.0, 19.0));
            match color {
                Some(color) => {
                    let token = gscore_layout::ColorToken::Highlight(color);
                    let paper = crate::canvas::color(gscore_layout::Theme::LIGHT.color(token));
                    painter.rect_filled(area, 2.0, paper);
                    let token = gscore_layout::ColorToken::HighlightEdge(color);
                    let edge = crate::canvas::color(gscore_layout::Theme::LIGHT.color(token));
                    let edge = Stroke::new(1.2, edge);
                    painter.rect_stroke(area, 2.0, edge, egui::StrokeKind::Inside);
                    let note = Color32::from_rgb(0x10, 0x10, 0x10);
                    music_glyph(painter, at(0.0, 5.5), "\u{E1D5}", 17.0, note);
                }
                None => {
                    let edge = Stroke::new(1.2, ink);
                    painter.rect_stroke(area, 2.0, edge, egui::StrokeKind::Inside);
                    painter.line_segment([area.left_bottom(), area.right_top()], edge);
                }
            }
        }
        Face::Palette => palette(painter, c, ink),
        Face::Golpe { below } => {
            let side = if below { 1.0 } else { -1.0 };
            for y in [0.0, 5.0] {
                let y = -y * side;
                painter.line_segment([at(-9.0, y), at(9.0, y)], Stroke::new(1.0, ink));
            }
            music_glyph(painter, at(0.0, 4.0 * side + 4.0), "\u{E842}", 26.0, ink);
        }
        Face::Enharmonic => {
            music_glyph(painter, at(-7.0, -1.0), "\u{E262}", 21.0, ink);
            music_glyph(painter, at(7.5, 4.0), "\u{E260}", 21.0, ink);
            painter.line_segment([at(-3.0, 8.0), at(3.0, -8.0)], Stroke::new(1.2, ink));
        }
        Face::Slash => {
            for y in [-6.0, 0.0, 6.0] {
                painter.line_segment([at(-10.0, y), at(10.0, y)], Stroke::new(0.8, ink));
            }
            painter.line_segment([at(-4.5, 6.0), at(4.5, -6.0)], Stroke::new(3.6, ink));
        }
        Face::Stem { up } => {
            let (note, baseline) = if up {
                ("\u{E1D5}", 7.0)
            } else {
                ("\u{E1D6}", -7.0)
            };
            music_glyph(painter, at(-4.0, baseline), note, 24.0, ink);
            let tip = if up { -7.0 } else { 7.0 };
            let stroke = Stroke::new(1.6, ink);
            painter.line_segment([at(6.5, -tip), at(6.5, tip)], stroke);
            for dx in [-3.0, 3.0] {
                painter.line_segment(
                    [at(6.5 + dx, tip - tip.signum() * 3.5), at(6.5, tip)],
                    stroke,
                );
            }
        }
        Face::Beam(kind) => {
            let stem = Stroke::new(1.3, ink);
            for x in [-9.0, 6.0] {
                painter.circle_filled(at(x, 7.0), 2.9, ink);
                painter.line_segment([at(x + 2.4, 7.0), at(x + 2.4, -8.0)], stem);
            }
            let (left, right) = (-6.6, 8.4);
            let beam = |from: f32, to: f32, y: f32| {
                painter.line_segment([at(from, y), at(to, y)], Stroke::new(2.8, ink));
            };
            match kind {
                BeamFace::Joined => {
                    beam(left, right, -7.0);
                    beam(left, right, -2.5);
                }
                BeamFace::Split => {
                    beam(left, left + 4.5, -7.0);
                    beam(right - 4.5, right, -7.0);
                }
                BeamFace::Outer => {
                    beam(left, right, -7.0);
                    beam(left, left + 4.5, -2.5);
                    beam(right - 4.5, right, -2.5);
                }
            }
        }
        Face::DeadSlap => {
            let stroke = Stroke::new(2.4, ink);
            painter.line_segment([at(-9.0, -11.0), at(9.0, 11.0)], stroke);
            painter.line_segment([at(-9.0, 11.0), at(9.0, -11.0)], stroke);
        }
        Face::Arpeggio { up } => {
            let stroke = Stroke::new(1.6, ink);
            let x = c.x;
            let (top, bottom) = (c.y - 11.0, c.y + 8.0);
            // A zigzag line, then the arrowhead at the pointing end.
            let step = (bottom - top) / 6.0;
            let mut points = Vec::with_capacity(7);
            for step_index in 0..6 {
                let y = top + step * step_index as f32;
                points.push(egui::pos2(
                    if step_index % 2 == 0 {
                        x - 2.0
                    } else {
                        x + 2.0
                    },
                    y,
                ));
            }
            painter.add(Shape::line(points, stroke));
            let tip = if up {
                egui::pos2(x, top - 4.0)
            } else {
                egui::pos2(x, bottom + 4.0)
            };
            let base = if up {
                egui::pos2(x, top)
            } else {
                egui::pos2(x, bottom)
            };
            painter.add(Shape::convex_polygon(
                vec![tip, base + vec2(4.0, 0.0), base + vec2(-4.0, 0.0)],
                ink,
                Stroke::NONE,
            ));
        }
        Face::PickSlide { down } => {
            lettering(painter, at(-6.0, 1.0), "x", 14.0, false, ink);
            // Screen y grows downwards: a slide down falls to the right.
            let slant = if down { 6.0 } else { -6.0 };
            let stroke = Stroke::new(1.5, ink);
            let (left, right) = (at(-1.0, 0.0), at(10.0, 0.0));
            let mut points = Vec::with_capacity(9);
            for step in 0..9 {
                let t = step as f32 / 8.0;
                points.push(egui::pos2(
                    left.x + (right.x - left.x) * t,
                    left.y + slant * (t - 0.5) + if step % 2 == 0 { -2.5 } else { 2.5 },
                ));
            }
            painter.add(Shape::line(points, stroke));
        }
        Face::GlyphMore {
            text,
            size,
            baseline,
        } => {
            music_glyph(painter, at(0.0, baseline), text, size, ink);
            more_corner(painter, rect, ink);
        }
        Face::Slide { from, to } => {
            let y = |level: i8| c.y - 6.0 * f32::from(level);
            let start = egui::pos2(rect.left() + 6.0, y(from));
            let end = egui::pos2(rect.right() - 6.0, y(to));
            painter.line_segment([start, end], Stroke::new(1.8, ink));
            for (level, point) in [(from, start), (to, end)] {
                if level == 0 {
                    painter.circle_filled(point, 3.0, ink);
                }
            }
        }
        Face::SlideTo { legato } => {
            let start = at(-8.0, 6.0);
            let end = at(8.0, -2.0);
            painter.line_segment([start, end], Stroke::new(1.8, ink));
            for point in [start, end] {
                painter.circle_filled(point, 3.0, ink);
            }
            if legato {
                let points = crescent(at(-9.0, -4.0), at(9.0, -8.0), -5.0, 1.4);
                fill_crescent(painter, &points, ink);
            }
        }
        Face::Break => {
            let stroke = Stroke::new(1.8, ink);
            let corner = at(6.0, -6.0);
            painter.line_segment([at(-10.0, -6.0), corner], stroke);
            painter.line_segment([corner, at(6.0, 3.0)], stroke);
            painter.add(Shape::convex_polygon(
                vec![at(6.0, 9.0), at(2.0, 3.0), at(10.0, 3.0)],
                ink,
                Stroke::NONE,
            ));
        }
        Face::Bars => {
            let stroke = Stroke::new(1.6, ink);
            painter.line_segment([at(-10.0, 7.0), at(10.0, 7.0)], stroke);
            for dx in [-6.0, 0.0, 6.0] {
                painter.line_segment([at(dx, -8.0), at(dx, 7.0)], stroke);
            }
        }
        Face::Design => {
            // The design mode: a bar line and a beat's guide (dashed), each with its drag
            // handle above it, pointing down at it as on the page.
            let stroke = Stroke::new(1.5, ink);
            painter.line_segment([at(-9.0, 8.0), at(9.0, 8.0)], stroke);
            painter.line_segment([at(6.0, -3.0), at(6.0, 8.0)], stroke);
            let mut y = -3.0;
            while y < 8.0 {
                painter.line_segment([at(-6.0, y), at(-6.0, (y + 2.5).min(8.0))], stroke);
                y += 4.5;
            }
            for dx in [-6.0, 6.0] {
                painter.add(Shape::convex_polygon(
                    vec![at(dx - 3.0, -9.5), at(dx + 3.0, -9.5), at(dx, -5.0)],
                    ink,
                    Stroke::NONE,
                ));
            }
        }
        Face::Tempo => {
            music_glyph(painter, at(-5.0, 7.0), "\u{ECA5}", 22.0, ink);
            lettering(painter, at(6.0, 1.0), "=", 13.0, false, ink);
        }
        Face::TimeSig => {
            for dy in [-5.5, 5.5] {
                music_glyph(painter, at(0.0, dy), "\u{E084}", 20.0, ink);
            }
        }
        Face::KeySig => {
            // F#, C# and G# as a treble staff places them.
            for (dx, dy) in [(-7.0, -2.0), (0.0, 4.0), (7.0, -5.0)] {
                music_glyph(painter, at(dx, dy), "\u{E262}", 20.0, ink);
            }
        }
        Face::Section => {
            let frame = Rect::from_center_size(c, vec2(16.0, 17.0));
            painter.rect_stroke(frame, 2.0, Stroke::new(1.4, ink), egui::StrokeKind::Inside);
            lettering(painter, c, "A", 12.0, false, ink);
        }
        Face::RepeatStart => music_glyph(painter, at(0.0, 12.0), "\u{E040}", 24.0, ink),
        Face::RepeatEnd => music_glyph(painter, at(0.0, 12.0), "\u{E041}", 24.0, ink),
        Face::DoubleBar => music_glyph(painter, at(0.0, 12.0), "\u{E031}", 24.0, ink),
        Face::Endings => {
            let stroke = Stroke::new(1.6, ink);
            painter.line_segment([at(-10.0, -9.0), at(10.0, -9.0)], stroke);
            painter.line_segment([at(-10.0, -9.0), at(-10.0, 6.0)], stroke);
            lettering(painter, at(1.0, 0.0), "1.", 12.0, false, ink);
        }
        Face::Swing => {
            // Bravura's text notes: bracket start, quarter, 3, eighth, bracket end.
            music_glyph(
                painter,
                at(0.0, 8.0),
                "\u{E201}\u{E1F1}\u{E202}\u{E1F3}\u{E203}",
                15.0,
                ink,
            );
        }
        Face::Fermata => music_glyph(painter, at(0.0, 4.0), "\u{E4C0}", 30.0, ink),
        Face::FreeTime => {
            // A dashed barline, as a free-time bar ends.
            let stroke = Stroke::new(1.8, ink);
            for step in 0..5 {
                let y = -11.0 + step as f32 * 4.8;
                painter.line_segment([at(0.0, y), at(0.0, y + 3.0)], stroke);
            }
        }
        // Bravura's bar-repetition signs, as the score writes them.
        Face::SimileSingle => music_glyph(painter, at(0.0, 0.0), "\u{E500}", 24.0, ink),
        Face::SimileDouble => music_glyph(painter, at(0.0, 0.0), "\u{E501}", 24.0, ink),
    }
}

/// The tuplet digits of `text`: 0-9 from U+E880, the colon at U+E88A.
pub(crate) fn tuplet_digits(text: &str) -> String {
    text.chars()
        .filter_map(|ch| match ch {
            ':' => char::from_u32(0xE88A),
            _ => ch.to_digit(10).and_then(|d| char::from_u32(0xE880 + d)),
        })
        .collect()
}

/// A tuplet bracket across `rect` (hooks pointing down) with `text` in its gap: tuplet
/// digits, or bold italic letters when `letters`. With `more`, a small triangle in the
/// bottom right corner says the tile opens a dialog.
pub(crate) fn tuplet_bracket(
    painter: &Painter,
    rect: Rect,
    text: &str,
    letters: bool,
    ink: Color32,
    more: bool,
) {
    let scale = (rect.height() / 32.0).max(0.5);
    let c = rect.center();
    let line_y = c.y - 3.0 * scale;
    let half = if letters {
        let mut job = LayoutJob::default();
        job.append(
            text,
            0.0,
            TextFormat {
                font_id: bold(11.0 * scale),
                color: ink,
                italics: true,
                ..Default::default()
            },
        );
        let galley = painter.layout_job(job);
        let size = galley.size();
        painter.galley(
            egui::pos2(c.x - size.x / 2.0, line_y - size.y / 2.0),
            galley,
            ink,
        );
        size.x / 2.0
    } else {
        // Tuplet digits are about 0.3 em tall: their baseline goes that far below the
        // bracket's middle, half of it.
        let size = 26.0 * scale;
        let digits = tuplet_digits(text);
        let width = painter
            .layout_no_wrap(digits.clone(), music(size), ink)
            .size()
            .x;
        music_glyph(
            painter,
            egui::pos2(c.x, line_y + size * 0.15),
            &digits,
            size,
            ink,
        );
        width / 2.0
    };
    let stroke = Stroke::new(1.3 * scale, ink);
    let gap = 2.0 * scale;
    let (left, right) = (rect.left() + 3.0 * scale, rect.right() - 3.0 * scale);
    let hook = 4.0 * scale;
    for (from, to) in [
        (left, (c.x - half - gap).max(left)),
        ((c.x + half + gap).min(right), right),
    ] {
        if to - from > 1.0 {
            painter.line_segment([egui::pos2(from, line_y), egui::pos2(to, line_y)], stroke);
        }
    }
    for x in [left, right] {
        painter.line_segment(
            [egui::pos2(x, line_y), egui::pos2(x, line_y + hook)],
            stroke,
        );
    }
    if more {
        more_corner(painter, rect, ink);
    }
}

/// A bend: a quarter ellipse that leaves level and rises straight into the base of a solid
/// arrowhead, like the score's bend.
fn paint_bend(painter: &Painter, rect: Rect, ink: Color32) {
    const QUARTER_ELLIPSE: f32 = 0.552_284_8;
    let c = rect.center();
    let at = |dx: f32, dy: f32| egui::pos2(c.x + dx, c.y + dy);
    let start = at(-8.0, 8.0);
    let tip = at(5.0, -10.0);
    let base = tip + vec2(0.0, 7.0);
    painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
        [
            start,
            egui::pos2(start.x + (base.x - start.x) * QUARTER_ELLIPSE, start.y),
            egui::pos2(base.x, base.y + (start.y - base.y) * QUARTER_ELLIPSE),
            base,
        ],
        false,
        Color32::TRANSPARENT,
        Stroke::new(1.8, ink),
    ));
    painter.add(Shape::convex_polygon(
        vec![tip, base + vec2(4.0, 0.5), base + vec2(-4.0, 0.5)],
        ink,
        Stroke::NONE,
    ));
}

/// A whammy dip: down and back up.
fn paint_whammy(painter: &Painter, rect: Rect, ink: Color32) {
    let c = rect.center();
    let at = |dx: f32, dy: f32| egui::pos2(c.x + dx, c.y + dy);
    let points = vec![at(-10.0, -4.0), at(-5.0, -4.0), at(0.0, 6.0), at(5.0, -4.0)];
    painter.add(Shape::line(points, Stroke::new(1.8, ink)));
    painter.line_segment([at(5.0, -4.0), at(10.0, -4.0)], Stroke::new(1.8, ink));
}

/// The small triangle in a tile's bottom right corner that says it opens a dialog.
pub(super) fn more_corner(painter: &Painter, rect: Rect, ink: Color32) {
    let corner = rect.right_bottom() - vec2(2.0, 2.0);
    painter.add(Shape::convex_polygon(
        vec![corner, corner - vec2(6.0, 0.0), corner - vec2(0.0, 6.0)],
        ink,
        Stroke::NONE,
    ));
}

/// A painter's palette: an oval with a notch for the thumb and four dabs of color on it.
fn palette(painter: &Painter, c: Pos2, ink: Color32) {
    use gscore_model::Highlight;
    /// Its size in the tile.
    const SCALE: f32 = 0.85;
    let at = |x: f32, y: f32| c + vec2(x, y) * SCALE;
    let curve = |from: Pos2, a: Pos2, b: Pos2, to: Pos2| {
        egui::epaint::CubicBezierShape::from_points_stroke(
            [from, a, b, to],
            false,
            Color32::TRANSPARENT,
            Stroke::new(1.3, ink),
        )
    };
    // Around from the lower right: over the top, back along the bottom, and the notch.
    painter.add(curve(
        at(4.5, 2.5),
        at(8.0, 2.5),
        at(11.0, 2.5),
        at(11.0, -1.0),
    ));
    painter.add(curve(
        at(11.0, -1.0),
        at(11.0, -6.0),
        at(6.0, -9.0),
        at(0.0, -9.0),
    ));
    painter.add(curve(
        at(0.0, -9.0),
        at(-6.5, -9.0),
        at(-11.0, -5.0),
        at(-11.0, 0.0),
    ));
    painter.add(curve(
        at(-11.0, 0.0),
        at(-11.0, 5.5),
        at(-6.0, 9.0),
        at(0.0, 9.0),
    ));
    painter.add(curve(
        at(0.0, 9.0),
        at(4.0, 9.0),
        at(2.5, 6.5),
        at(2.0, 5.0),
    ));
    painter.add(curve(
        at(2.0, 5.0),
        at(1.5, 3.5),
        at(3.0, 2.5),
        at(4.5, 2.5),
    ));
    for (x, y, color) in [
        (-6.0, 2.0, Highlight::Red),
        (-5.5, -3.5, Highlight::Yellow),
        (0.0, -5.5, Highlight::Green),
        (5.5, -3.0, Highlight::Purple),
    ] {
        let token = gscore_layout::ColorToken::HighlightEdge(color);
        let dab = crate::canvas::color(gscore_layout::Theme::LIGHT.color(token));
        painter.circle_filled(at(x, y), 2.0 * SCALE, dab);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tiles::TILE;

    /// How far each side of `face`'s ink reaches past a tile of `size` (left, top, right,
    /// bottom; positive: outside the tile).
    fn overflow(ctx: &egui::Context, face: Face<'_>, size: egui::Vec2) -> [f32; 4] {
        let rect = Rect::from_min_size(egui::pos2(100.0, 100.0), size);
        let mut bounds = Rect::NOTHING;
        // Two frames: fonts set before the first are in use from the second.
        for _ in 0..2 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let painter = ui.ctx().layer_painter(egui::LayerId::background());
                paint_face(&painter, rect, face, Color32::WHITE);
            });
            output.textures_delta.clear();
            bounds = output.shapes.iter().fold(Rect::NOTHING, |all, clipped| {
                all.union(clipped.shape.visual_bounding_rect())
            });
        }
        [
            rect.left() - bounds.left(),
            rect.top() - bounds.top(),
            bounds.right() - rect.right(),
            bounds.bottom() - rect.bottom(),
        ]
    }

    /// The track panel's staff switches.
    fn staff_switches() -> [Face<'static>; 5] {
        use crate::app::track_panel::look;
        [
            look::NOTATION_FACE,
            look::TABLATURE_FACE,
            look::SLASH_FACE,
            Face::SingleStaff,
            Face::GrandStaff,
        ]
    }

    #[test]
    fn every_face_fits_inside_its_tile() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let (notes, wide) = super::super::edit_palette::faces();
        let regular = notes
            .into_iter()
            .chain(super::super::edit_staff::faces())
            .chain(super::super::edit_effects::faces())
            .chain(super::super::edit_dynamics::faces())
            .chain(staff_switches());
        let wide_size = vec2(TILE.x * 1.5, TILE.y);
        let mut misfits = Vec::new();
        for (face, size) in regular
            .map(|face| (face, TILE))
            .chain(wide.into_iter().map(|face| (face, wide_size)))
        {
            let sides = overflow(&ctx, face, size);
            // A little room to the tile's edge, so neighbouring signs never touch.
            if sides.iter().any(|&side| side > -1.0) {
                misfits.push(format!("{face:?}: {sides:?}"));
            }
        }
        assert!(
            misfits.is_empty(),
            "faces past their tile:\n{}",
            misfits.join("\n")
        );
    }

    /// Every face on its tile (outlined), light and dark, so a change is seen next to the
    /// others.
    #[test]
    fn the_faces_match_their_snapshot() {
        let _gpu = crate::test_support::lock_gpu();
        let (notes, wide) = super::super::edit_palette::faces();
        let mut faces: Vec<(Face<'static>, egui::Vec2)> = notes
            .into_iter()
            .chain(super::super::edit_staff::faces())
            .chain(super::super::edit_effects::faces())
            .chain(super::super::edit_dynamics::faces())
            .chain(staff_switches())
            .map(|face| (face, TILE))
            .collect();
        faces.extend(
            wide.into_iter()
                .map(|face| (face, vec2(TILE.x * 1.5, TILE.y))),
        );
        const COLUMNS: usize = 12;
        let rows = faces.len().div_ceil(COLUMNS);
        let pitch = vec2(TILE.x * 1.5 + 6.0, TILE.y + 6.0);
        let half = vec2(COLUMNS as f32 * pitch.x + 6.0, rows as f32 * pitch.y + 6.0);
        let mut harness = egui_kittest::Harness::builder()
            .with_size(vec2(half.x, 2.0 * half.y))
            .with_pixels_per_point(2.0)
            .wgpu()
            .build_ui(move |ui| {
                crate::fonts::install(ui.ctx());
                for (index, (ground, ink)) in [
                    (Color32::WHITE, Color32::from_gray(30)),
                    (Color32::from_gray(36), Color32::from_gray(225)),
                ]
                .into_iter()
                .enumerate()
                {
                    let origin = egui::pos2(0.0, index as f32 * half.y);
                    let painter = ui.painter();
                    painter.rect_filled(Rect::from_min_size(origin, half), 0.0, ground);
                    for (at, (face, size)) in faces.iter().enumerate() {
                        let cell = vec2(
                            (at % COLUMNS) as f32 * pitch.x,
                            (at / COLUMNS) as f32 * pitch.y,
                        );
                        let rect = Rect::from_min_size(origin + vec2(6.0, 6.0) + cell, *size);
                        painter.rect_stroke(
                            rect,
                            4.0,
                            Stroke::new(0.5, ink.gamma_multiply(0.3)),
                            egui::StrokeKind::Outside,
                        );
                        paint_face(painter, rect, *face, ink);
                    }
                }
            });
        harness.run();
        harness.snapshot("palette_faces");
    }
}
