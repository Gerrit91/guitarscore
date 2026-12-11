//! The H/P of a hammer-on grace note and its slur, on the notation staff and the tab.

use super::graces::Grace;
use super::{Column, Item, Tops};
use crate::Context;
use crate::draw::{ColorToken, DrawOp, Point, TextAnchor, TextFont};
use crate::notation::{self, NotationItem};

/// The H (hammer-on) or P (pull-off) of a grace note with a hammer transition, with a slur
/// from the grace note to its main note on both staves.
pub(super) fn draw_hammer(
    center: f32,
    main_x: f32,
    tops: Tops,
    column: &Column,
    notes: &[&Grace],
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    let Some(grace) = notes.iter().find(|grace| grace.hammer) else {
        return;
    };
    let Some(line) = grace.line else {
        return;
    };
    let main = column.items.iter().find_map(|item| match item {
        Item::Fret(fret) if fret.line == line && !fret.tie_destination => Some(fret),
        _ => None,
    });
    let (Some(grace_fret), Some(main)) = (grace.fret, main) else {
        return;
    };
    let Some(main_fret) = main.fret else {
        return;
    };
    let letter = if main_fret >= grace_fret { "H" } else { "P" };
    let label = |y: f32, ops: &mut Vec<DrawOp>| {
        ops.push(DrawOp::Text {
            text: letter.to_owned(),
            at: Point::new(center, y),
            size: 1.0,
            font: TextFont::Regular,
            anchor: TextAnchor::Middle,
            color: ColorToken::Notation,
        });
    };
    if let Some(top) = tops.notation {
        label(top - 2.2, ops);
        // The slur dips from the grace head to the main note's head.
        let grace_position = notes.iter().find_map(|grace| grace.position);
        let main_position = column
            .notation
            .iter()
            .flatten()
            .find_map(|item| match item {
                NotationItem::Chord(chord) => chord
                    .heads
                    .iter()
                    .find(|head| head.string == u8::try_from(line.saturating_add(1)).ok())
                    .map(|head| head.position),
                NotationItem::Rest { .. } => None,
            });
        if let (Some(grace_position), Some(main_position)) = (grace_position, main_position) {
            // Under both heads (a grace note's stem points up), from the middle of the small
            // head to the middle of the main one, as Guitar Pro writes it.
            let from = Point::new(
                center,
                notation::y_of(top, grace_position) + GRACE_SLUR_OFFSET,
            );
            let to = Point::new(main_x, notation::y_of(top, main_position) + SLUR_OFFSET);
            let depth = ((to.x - from.x) * 0.2).clamp(0.3, 0.8);
            let _ = notation::draw_round_slur(from, to, depth, 1.0, ColorToken::Notation, ops);
        }
    }
    if tops.show_tab {
        label(tops.tab - 2.2, ops);
        // Over both numbers, from the middle of one to the middle of the other, as Guitar
        // Pro writes it.
        let y = tops.tab + ctx.staff.line_y(line) - ctx.options.fret_size * TAB_SLUR_REACH;
        let (from, to) = (Point::new(center, y), Point::new(main_x, y));
        let depth = ((to.x - from.x) * 0.2).clamp(0.3, 0.7);
        let _ = notation::draw_round_slur(from, to, depth, -1.0, ColorToken::Notation, ops);
    }
}

/// A grace slur on the notation staff: how far below the small head's and the main head's
/// middles its ends stand.
const GRACE_SLUR_OFFSET: f32 = 0.6;
const SLUR_OFFSET: f32 = 0.85;
/// How far above the string line a grace slur on the tab starts (a share of the fret
/// number's size: clear of the digits).
const TAB_SLUR_REACH: f32 = 0.7;
