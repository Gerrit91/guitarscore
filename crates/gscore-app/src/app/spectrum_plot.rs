//! Shared log-frequency plot for the EQ, compressor and Spectrum block.

use super::{spectrum::Spectrum, style::TOKENS};
use egui::{Align2, Color32, FontId, Mesh, Painter, Pos2, Rect, Shape, Stroke, pos2};
use gscore_audio::{SPECTRUM_BANDS, SPECTRUM_FLOOR_DB, SPECTRUM_TOP_DB};

const PEAK: Color32 = TOKENS.text;
const LEVEL: Color32 = TOKENS.accent;
pub(super) const INK: Color32 = TOKENS.chrome;
const LABEL: Color32 = TOKENS.text_weak;
const STEPS: usize = 12;
const LOW: f32 = 20.0;
const HIGH: f32 = 20_000.0;

pub(super) fn share_frequency(share: f32) -> f32 {
    LOW * (HIGH / LOW).powf(share.clamp(0.0, 1.0))
}

pub(super) fn x_of(hz: f32, rect: Rect) -> f32 {
    let share = (hz.clamp(LOW, HIGH) / LOW).ln() / (HIGH / LOW).ln();
    rect.left() + rect.width() * share
}

pub(super) fn frequency_at(x: f32, rect: Rect) -> f32 {
    if rect.width() <= 0.0 {
        return LOW;
    }
    share_frequency((x - rect.left()) / rect.width())
}

/// A continuous wash for the EQ, or translucent columns under the live trace.
pub(super) fn fill(painter: &Painter, points: &[Pos2], base: f32, color: Color32, bars: bool) {
    let mut mesh = Mesh::default();
    mesh.reserve_vertices(points.len() * 2);
    mesh.reserve_triangles(points.len() * 2);
    for (i, &point) in points.iter().enumerate() {
        // The only inputs are the fixed-size FFT and EQ curves.
        let n = (i * 2) as u32;
        // Fade at the band boundaries. The columns share the line's vertices
        // even on steep slopes, so the trace never cuts through a bar.
        let phase = i % STEPS;
        let edge = bars && phase.abs_diff(STEPS / 2) <= 1;
        mesh.colored_vertex(
            point,
            if edge {
                color.gamma_multiply(0.35)
            } else {
                color
            },
        );
        mesh.colored_vertex(pos2(point.x, base), Color32::TRANSPARENT);
        if n >= 2 {
            mesh.add_triangle(n - 2, n - 1, n);
            mesh.add_triangle(n, n - 1, n + 1);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// Reserve the axes outside the data area. Handles and the trace share this rectangle.
pub(super) fn grid(painter: &Painter, frame: Rect, eq: bool) -> Rect {
    painter.rect_filled(frame, 5.0, INK);
    let mut rect = frame;
    rect.min.x += 32.0_f32.min(frame.width() * 0.25);
    rect.max.x -= 36.0_f32.min(frame.width() * 0.2);
    rect.min.y += 25.0;
    rect.max.y -= 21.0;
    let font = FontId::proportional(10.0);
    let top = frame.top() + 4.0;
    painter.text(
        pos2(frame.left() + 7.0, top),
        Align2::LEFT_TOP,
        if eq { "Gain · dB" } else { "Level · dBFS" },
        font.clone(),
        LABEL,
    );
    painter.text(
        pos2(frame.right() - 7.0, frame.bottom() - 3.0),
        Align2::RIGHT_BOTTOM,
        "Hz",
        font.clone(),
        LABEL,
    );
    if eq {
        painter.text(
            pos2(frame.right() - 7.0, top),
            Align2::RIGHT_TOP,
            "Level · dBFS",
            font.clone(),
            LABEL,
        );
    }
    if frame.width() > 465.0 {
        let x = if eq {
            rect.center().x
        } else {
            frame.left() + 159.0
        };
        for (start, name, color) in [
            (x - 67.0, "Level", LEVEL),
            (x - 4.0, "Peak hold", PEAK.gamma_multiply(0.6)),
        ] {
            painter.line_segment(
                [pos2(start, top + 7.0), pos2(start + 13.0, top + 7.0)],
                Stroke::new(1.5, color),
            );
            painter.text(
                pos2(start + 18.0, top),
                Align2::LEFT_TOP,
                name,
                font.clone(),
                LABEL,
            );
        }
    }
    for (db, label) in [
        (0.0, "0"),
        (-20.0, "−20"),
        (-40.0, "−40"),
        (-60.0, "−60"),
        (-80.0, "−80"),
        (-100.0, "−100"),
    ] {
        if rect.height() < 80.0 && !matches!(label, "0" | "−40" | "−80") {
            continue;
        }
        let y = y_of(db, rect);
        if !eq {
            tick(painter, rect, y, label);
        }
        painter.text(
            pos2(rect.right() + 6.0, y),
            Align2::LEFT_CENTER,
            label,
            font.clone(),
            LABEL,
        );
    }
    for (hz, label) in [
        (20.0, "20"),
        (50.0, "50"),
        (100.0, "100"),
        (200.0, "200"),
        (500.0, "500"),
        (1000.0, "1k"),
        (2000.0, "2k"),
        (5000.0, "5k"),
        (10000.0, "10k"),
        (20000.0, "20k"),
    ] {
        let x = x_of(hz, rect);
        let major = matches!(label, "100" | "1k" | "10k");
        painter.line_segment(
            [pos2(x, rect.top()), pos2(x, rect.bottom())],
            Stroke::new(1.0, LABEL.gamma_multiply(if major { 0.22 } else { 0.09 })),
        );
        if major || rect.width() >= 400.0 {
            painter.text(
                pos2(x, frame.bottom() - 3.0),
                Align2::CENTER_BOTTOM,
                label,
                FontId::proportional(10.0),
                LABEL,
            );
        }
    }
    rect
}

pub(super) fn tick(painter: &Painter, rect: Rect, y: f32, label: &str) {
    painter.line_segment(
        [pos2(rect.left(), y), pos2(rect.right(), y)],
        Stroke::new(
            1.0,
            LABEL.gamma_multiply(if label == "0" { 0.36 } else { 0.12 }),
        ),
    );
    painter.text(
        pos2(rect.left() - 8.0, y),
        Align2::RIGHT_CENTER,
        label,
        FontId::proportional(10.0),
        LABEL,
    );
}

fn y_of(db: f32, rect: Rect) -> f32 {
    rect.top() + rect.height() * (SPECTRUM_TOP_DB - db) / (SPECTRUM_TOP_DB - SPECTRUM_FLOOR_DB)
}

/// Monotone cubic interpolation through the band centres. A local maximum has
/// zero slope so a narrow peak rounds off without overshooting its measured level.
fn curve(rect: Rect, levels: &[f32; SPECTRUM_BANDS]) -> Vec<Pos2> {
    let width = rect.width() / SPECTRUM_BANDS as f32;
    let mut points = Vec::with_capacity(STEPS * SPECTRUM_BANDS);
    let tangent = |left: f32, right: f32| {
        if left * right > 0.0 {
            2.0 * left * right / (left + right)
        } else {
            0.0
        }
    };
    for (i, pair) in levels.windows(2).enumerate() {
        let &[a, b] = pair else { continue };
        let prev = levels.get(i.saturating_sub(1)).copied().unwrap_or(a);
        let next = levels.get(i + 2).copied().unwrap_or(b);
        let m = tangent(a - prev, b - a);
        let n = tangent(b - a, next - b);
        for step in 0..STEPS {
            let t = step as f32 / STEPS as f32;
            let u = 1.0 - t;
            let db = a + (b - a) * t * t * (3.0 - 2.0 * t) + t * u * (u * m - t * n);
            points.push(pos2(
                rect.left() + width * (i as f32 + 0.5 + t),
                y_of(db, rect),
            ));
        }
    }
    if let Some(&last) = levels.last() {
        points.push(pos2(rect.right() - width * 0.5, y_of(last, rect)));
    }
    points
}

#[test]
fn spectrum_curve_keeps_a_narrow_peak_without_overshoot() {
    let rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(SPECTRUM_BANDS as f32, 100.0));
    let mut bands = [-90.0; SPECTRUM_BANDS];
    bands[6] = -12.0;
    bands[7] = -20.0;
    let points = curve(rect, &bands);
    assert!(points.contains(&pos2(6.5, 12.0)));
    assert!(points.iter().all(|p| (12.0..=90.0).contains(&p.y)));
    assert!(points.windows(2).all(|p| p[0].x < p[1].x));
}

/// Both outlines pass through the measured values at the band centres. Between
/// centres, limit the held curve to the outside of the live one.
pub(super) fn trace(painter: &Painter, rect: Rect, spectrum: &Spectrum, opacity: f32) {
    if spectrum
        .peaks
        .iter()
        .all(|&db| db <= SPECTRUM_FLOOR_DB + 0.5)
    {
        return;
    }
    let mut peaks = curve(rect, &spectrum.peaks);
    if spectrum.live.iter().any(|&db| db > SPECTRUM_FLOOR_DB + 0.5) {
        let points = curve(rect, &spectrum.live);
        for (peak, point) in peaks.iter_mut().zip(&points) {
            peak.y = peak.y.min(point.y);
        }
        fill(
            painter,
            &points,
            rect.bottom(),
            LEVEL.gamma_multiply(0.55 * opacity),
            true,
        );
        painter.add(Shape::line(
            points,
            Stroke::new(1.7, LEVEL.gamma_multiply(0.82 * opacity)),
        ));
    }
    if spectrum.live != spectrum.peaks {
        painter.add(Shape::line(
            peaks,
            Stroke::new(1.25, PEAK.gamma_multiply(0.53 * opacity)),
        ));
    }
}

pub(super) fn analyser(painter: &Painter, rect: Rect, bands: &Spectrum, hover: Option<Pos2>) {
    let rect = grid(painter, rect, false);
    if bands.peaks.iter().all(|&db| db <= SPECTRUM_FLOOR_DB + 0.5) {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Play to see the track's frequencies",
            FontId::proportional(12.0),
            LABEL,
        );
        return;
    }
    trace(painter, rect, bands, 1.0);
    if let Some(pos) = hover.filter(|pos| rect.contains(*pos)) {
        let i = (((pos.x - rect.left()) / rect.width() * SPECTRUM_BANDS as f32) as usize)
            .min(SPECTRUM_BANDS - 1);
        if let Some((&db, &peak)) = bands.live.get(i).zip(bands.peaks.get(i)) {
            let share = (i as f32 + 0.5) / SPECTRUM_BANDS as f32;
            let x = rect.left() + share * rect.width();
            painter.line_segment(
                [pos2(x, rect.top()), pos2(x, rect.bottom())],
                Stroke::new(1.0, LABEL.gamma_multiply(0.55)),
            );
            painter.circle_filled(pos2(x, y_of(db, rect)), 3.0, TOKENS.text);
            let text = format!(
                "{:.0} Hz   {db:.1} dBFS   Peak {peak:.1}",
                share_frequency(share)
            );
            painter.text(
                pos2(rect.right() + 28.0, rect.top() - 14.0),
                Align2::RIGHT_CENTER,
                text,
                FontId::proportional(11.0),
                TOKENS.text,
            );
        }
    }
}
