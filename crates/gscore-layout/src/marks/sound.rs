//! Sound changes have their own row above any beat text.

use super::{
    ColorToken, Context, DrawOp, Placed, Point, ScoreMark, ScoreMarkKind, TextAnchor, TextFont,
    thousandths,
};
use crate::draw::Rect;

const ICON: f32 = 1.8;
const HEIGHT: f32 = 1.65;
const SIZE: f32 = 1.2;

pub(super) fn draw(
    placed: &Placed<'_>,
    xs: &[f32],
    baseline: f32,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
    clickable: &mut Vec<ScoreMark>,
) {
    let switches = &placed.marks.sound_switches;
    let anchor = |position: f32| {
        placed
            .layout
            .switch_x(xs, position, placed.right)
            .unwrap_or(placed.content)
    };
    let mut left = placed.left;
    for (i, (position, name)) in switches.iter().enumerate() {
        let right = switches
            .get(i.saturating_add(1))
            .map_or(placed.right, |s| anchor(s.0))
            - 0.15;
        // Keep the waveform on its beat. Only move back enough to fit the icon
        // when a change is at the very end of a bar.
        let x = anchor(*position).min(right - ICON).max(left);
        let room = (right - x).max(0.0);
        let label = fit(name, room - ICON - 0.35, ctx);
        let width = (ICON + ctx.fonts.text.width(&label, SIZE) + 0.35).min(room);
        let y = baseline - 1.2;
        let from = ops.len();
        ops.push(DrawOp::Rect {
            rect: Rect {
                origin: Point::new(x, y),
                width,
                height: HEIGHT,
            },
            color: ColorToken::SoundChange,
        });
        let center = y + HEIGHT / 2.0;
        for (offset, half) in [(0.35, 0.2), (0.66, 0.55), (0.97, 0.35), (1.28, 0.17)] {
            let px = x + offset * width.min(ICON) / ICON;
            ops.push(DrawOp::Line {
                from: Point::new(px, center - half),
                to: Point::new(px, center + half),
                thickness: 0.16,
                color: ColorToken::Notation,
            });
        }
        if !label.is_empty() {
            ops.push(DrawOp::Text {
                text: label,
                at: Point::new(x + ICON, baseline),
                size: SIZE,
                font: TextFont::Regular,
                anchor: TextAnchor::Start,
                color: ColorToken::Notation,
            });
        }
        let kind = gscore_model::MarkKind::Sound;
        crate::movable::tag(ops, from, kind, None, anchor(*position), baseline);
        clickable.push(ScoreMark::new(
            ScoreMarkKind::SoundSwitch {
                track: gscore_model::TrackIndex::new(placed.marks.track),
                measure: placed.layout.index(),
                position: thousandths(*position),
            },
            x,
            y,
            x + width,
            y + HEIGHT,
        ));
        left = x + width + 0.15;
    }
}

fn fit(name: &str, room: f32, ctx: &Context<'_>) -> String {
    let width = |s: &str| ctx.fonts.text.width(s, SIZE);
    if width(name) <= room {
        return name.to_owned();
    }
    let mut remaining = room - width("…");
    if remaining < 0.0 {
        return String::new();
    }
    let mut label = String::new();
    for c in name.chars() {
        remaining -= width(c.encode_utf8(&mut [0; 4]));
        if remaining < 0.0 {
            break;
        }
        label.push(c);
    }
    label.push('…');
    label
}
