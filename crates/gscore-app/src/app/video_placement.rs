//! egui points to physical pixels for a native child view (the Windows/macOS video).
//!
//! Kept out of `webview_video` (which is compiled only on Windows and macOS) so the
//! conversion and its tests run on Linux too. The GTK host has its own conversion to
//! logical pixels (`gscore-gtk`), because GTK applies the display scale itself.

#![cfg_attr(not(any(target_os = "windows", target_os = "macos")), allow(dead_code))]

use egui::Rect;

/// Where the child view sits, in physical pixels relative to the window's client area.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Placement {
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

/// egui points to physical pixels: `pixels_per_point` is the window's native scale times
/// the interface zoom.
pub(crate) fn physical(rect: Rect, pixels_per_point: f32) -> Placement {
    let scale = if pixels_per_point.is_finite() && pixels_per_point > 0.0 {
        pixels_per_point
    } else {
        1.0
    };
    let pixels = |value: f32| -> i32 {
        if !value.is_finite() {
            return 0;
        }
        (value * scale).round().clamp(0.0, i32::MAX as f32) as i32
    };
    Placement {
        x: pixels(rect.min.x),
        y: pixels(rect.min.y),
        width: u32::try_from(pixels(rect.width())).unwrap_or(1).max(1),
        height: u32::try_from(pixels(rect.height())).unwrap_or(1).max(1),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn egui_points_become_physical_pixels() {
        let rect = Rect::from_min_size(egui::pos2(10.0, 20.5), egui::vec2(480.0, 270.0));
        assert_eq!(
            physical(rect, 1.0),
            Placement {
                x: 10,
                y: 21,
                width: 480,
                height: 270
            }
        );
        // A 2x display and the interface zoom both scale the picture.
        assert_eq!(
            physical(rect, 2.0),
            Placement {
                x: 20,
                y: 41,
                width: 960,
                height: 540
            }
        );
        // A hostile scale or rectangle never makes a negative or zero-sized view.
        assert_eq!(
            physical(
                Rect::from_min_size(egui::pos2(-5.0, 0.0), egui::vec2(0.0, 0.0)),
                f32::NAN
            ),
            Placement {
                x: 0,
                y: 0,
                width: 1,
                height: 1
            }
        );
    }

    #[test]
    fn a_negative_rectangle_is_clamped() {
        let rect = Rect::from_min_size(egui::pos2(-100.0, -50.0), egui::vec2(30.0, 40.0));
        assert_eq!(
            physical(rect, 1.5),
            Placement {
                x: 0,
                y: 0,
                width: 45,
                height: 60
            }
        );
    }
}
