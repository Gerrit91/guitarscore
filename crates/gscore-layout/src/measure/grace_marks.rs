//! The H/P of a hammer-on grace note and its slur, on the notation staff and the tab.

use super::graces::Grace;
use super::{Column, Item, Tops};
use crate::Context;
use crate::draw::{ColorToken, DrawOp, Point, TextAnchor, TextFont};
use crate::notation::{self, NotationItem};
use gscore_model::MarkKind;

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
    let string = crate::movable::string_of(line);
    let label = |y: f32, kind: MarkKind, edge: f32, ops: &mut Vec<DrawOp>| {
        let from = ops.len();
        ops.push(DrawOp::Text {
            text: letter.to_owned(),
            at: Point::new(center, y),
            size: crate::ornaments::LETTER_SIZE,
            font: TextFont::Regular,
            anchor: TextAnchor::Middle,
            color: ColorToken::Notation,
        });
        crate::movable::tag(ops, from, kind, string, main_x, edge);
    };
    if let Some(top) = tops.notation {
        // Above the staff, and above the grace note's stem and flag when it stands high.
        let highest = notes.iter().filter_map(|grace| grace.position).max();
        let stem_end = highest.map_or(f32::INFINITY, |position| {
            notation::y_of(top, position) - super::graces::STEM_LENGTH * super::graces::GRACE_SCALE
        });
        label(
            (top - 2.2).min(stem_end - LETTER_GAP),
            MarkKind::GraceStaff,
            top,
            ops,
        );
        // The slur dips from the grace head to the main note's head.
        let grace_position = notes.iter().find_map(|grace| grace.position);
        let main_head = column
            .notation
            .iter()
            .flatten()
            .find_map(|item| match item {
                NotationItem::Chord(chord) => chord
                    .heads
                    .iter()
                    .find(|head| head.string == u8::try_from(line.saturating_add(1)).ok())
                    .map(|head| (head.position, head.accidental.is_some())),
                NotationItem::Rest { .. } => None,
            });
        if let (Some(grace_position), Some((main_position, accidental))) =
            (grace_position, main_head)
        {
            // Under both heads (a grace note's stem points up), from the middle of the small
            // head to the middle of the main one, as Guitar Pro writes it.
            let from = Point::new(
                center,
                notation::y_of(top, grace_position) + GRACE_SLUR_OFFSET,
            );
            let main_y = notation::y_of(top, main_position);
            // With an accidental before the main head the slur ends under the accidental,
            // instead of running through it.
            let to = if accidental {
                Point::new(main_x - ACCIDENTAL_X, main_y + ACCIDENTAL_BELOW)
            } else {
                Point::new(main_x, main_y + SLUR_OFFSET)
            };
            let depth = ((to.x - from.x) * 0.2).clamp(0.3, 0.8);
            let _ = notation::draw_round_slur(from, to, depth, 1.0, ColorToken::Notation, ops);
            crate::movable::tag_slur(ops, MarkKind::GraceSlurStaff, string, main_x, top);
        }
    }
    if tops.show_tab {
        label(tops.tab - 2.2, MarkKind::GraceTab, tops.tab, ops);
        // Over both numbers, from the middle of one to the middle of the other, as Guitar
        // Pro writes it.
        let y = tops.tab + ctx.staff.line_y(line) - ctx.options.fret_size * TAB_SLUR_REACH;
        let (from, to) = (Point::new(center, y), Point::new(main_x, y));
        let depth = ((to.x - from.x) * 0.2).clamp(0.3, 0.7);
        let _ = notation::draw_round_slur(from, to, depth, -1.0, ColorToken::Notation, ops);
        crate::movable::tag_slur(ops, MarkKind::GraceSlurTab, string, main_x, tops.tab);
    }
}

/// A grace slur on the notation staff: how far below the small head's and the main head's
/// middles its ends stand.
const GRACE_SLUR_OFFSET: f32 = 0.6;
const SLUR_OFFSET: f32 = 0.85;
/// A slur ending under the main note's accidental: how far left of the head it ends (the
/// accidental's middle) and how far below the head's middle (clear of a sharp's foot).
const ACCIDENTAL_X: f32 = 1.1;
const ACCIDENTAL_BELOW: f32 = 2.1;
/// Room between a high grace note's stem end and its H/P above it.
pub(super) const LETTER_GAP: f32 = 0.4;
/// How far above the string line a grace slur on the tab starts (a share of the fret
/// number's size: clear of the digits).
const TAB_SLUR_REACH: f32 = 0.7;
