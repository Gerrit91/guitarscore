//! Field-by-field comparisons of beats and notes.

use crate::compare::{BeatContent, NoteContent};
use crate::diff::FieldChange;
use crate::effects::{OctaveSign, StrokeDirection};
use crate::views::{BeatKind, NoteKind};

use super::describe::{BeatExtra, duration_text, push, text_or_nothing, yes_no};
use super::values::*;

pub(crate) fn beat_fields(
    a: &BeatContent,
    b: &BeatContent,
    a_extra: &BeatExtra,
    b_extra: &BeatExtra,
) -> Vec<FieldChange> {
    let mut out = Vec::new();
    push(
        &mut out,
        "rest",
        yes_no(a.kind == BeatKind::Rest),
        yes_no(b.kind == BeatKind::Rest),
    );
    push(&mut out, "grace beat", yes_no(a.grace), yes_no(b.grace));
    push(
        &mut out,
        "duration",
        duration_text(&a.duration),
        duration_text(&b.duration),
    );
    if a_extra.note_value != b_extra.note_value {
        push(
            &mut out,
            "note value",
            note_value_denominator(a_extra.note_value),
            note_value_denominator(b_extra.note_value),
        );
    }
    if a_extra.dots != b_extra.dots {
        push(
            &mut out,
            "dots",
            dots_text(a_extra.dots),
            dots_text(b_extra.dots),
        );
    }
    if a_extra.tuplet != b_extra.tuplet {
        push(
            &mut out,
            "tuplet",
            tuplet_text(a_extra.tuplet),
            tuplet_text(b_extra.tuplet),
        );
    }
    if a.pick_stroke != b.pick_stroke {
        let format = |stroke: Option<StrokeDirection>| {
            stroke.map_or_else(
                || "nothing".to_owned(),
                |dir| direction_text(dir).to_owned(),
            )
        };
        push(
            &mut out,
            "pick stroke",
            format(a.pick_stroke),
            format(b.pick_stroke),
        );
    }
    push(
        &mut out,
        "brush stroke",
        stroke_text(a.brush_stroke.as_ref()),
        stroke_text(b.brush_stroke.as_ref()),
    );
    push(
        &mut out,
        "arpeggio",
        stroke_text(a.arpeggio.as_ref()),
        stroke_text(b.arpeggio.as_ref()),
    );
    if a.slap != b.slap {
        push(
            &mut out,
            "slap",
            slap_text(a.slap.as_ref()),
            slap_text(b.slap.as_ref()),
        );
    }
    if a.fade != b.fade {
        push(
            &mut out,
            "fade",
            fade_text(a.fade.as_ref()),
            fade_text(b.fade.as_ref()),
        );
    }
    if a.hairpin != b.hairpin {
        push(
            &mut out,
            "hairpin",
            hairpin_text(a.hairpin),
            hairpin_text(b.hairpin),
        );
    }
    push(&mut out, "wah", wah_text(a.wah), wah_text(b.wah));
    push(&mut out, "barre", barre_text(a.barre), barre_text(b.barre));
    push(&mut out, "golpe", golpe_text(a.golpe), golpe_text(b.golpe));
    push(
        &mut out,
        "highlight",
        highlight_text(a.highlight),
        highlight_text(b.highlight),
    );
    push(&mut out, "slashed", yes_no(a.slashed), yes_no(b.slashed));
    push(&mut out, "timer", yes_no(a.timer), yes_no(b.timer));
    push(
        &mut out,
        "stem direction",
        stem_text(a.stem_up),
        stem_text(b.stem_up),
    );
    push(&mut out, "beam", beam_text(a.beam), beam_text(b.beam));
    push(
        &mut out,
        "dead slapped",
        yes_no(a.dead_slapped),
        yes_no(b.dead_slapped),
    );
    push(
        &mut out,
        "rasgueado",
        rasgueado_text(a.rasgueado),
        rasgueado_text(b.rasgueado),
    );
    push(
        &mut out,
        "text",
        text_or_nothing(&a.text),
        text_or_nothing(&b.text),
    );
    if a.spacing != b.spacing {
        let format = |spacing: Option<f32>| {
            spacing.map_or_else(|| "nothing".to_owned(), |value| format!("{value}"))
        };
        push(
            &mut out,
            "beat offset",
            format(a.spacing),
            format(b.spacing),
        );
    }
    if a.whammy_bar != b.whammy_bar {
        push(
            &mut out,
            "whammy bar",
            whammy_text(a.whammy_bar.as_ref()),
            whammy_text(b.whammy_bar.as_ref()),
        );
    }
    if a.legato != b.legato {
        push(
            &mut out,
            "legato",
            legato_text(a.legato.as_ref()),
            legato_text(b.legato.as_ref()),
        );
    }
    if a.vibrato != b.vibrato {
        push(
            &mut out,
            "vibrato",
            vibrato_text(a.vibrato.as_ref()),
            vibrato_text(b.vibrato.as_ref()),
        );
    }
    if a_extra.chord != b_extra.chord || a_extra.legacy_chord != b_extra.legacy_chord {
        push(&mut out, "chord", chord_text(a_extra), chord_text(b_extra));
    }
    if a_extra.octave != b_extra.octave {
        let format = |octave: Option<OctaveSign>| {
            octave.map_or_else(|| "nothing".to_owned(), |sign| sign.label().to_owned())
        };
        push(
            &mut out,
            "octave",
            format(a_extra.octave),
            format(b_extra.octave),
        );
    }
    out
}

/// Every changed note field between two notes on the same string.
pub(crate) fn note_fields(a: &NoteContent, b: &NoteContent) -> Vec<FieldChange> {
    let mut out = Vec::new();
    if a.string != b.string {
        push(
            &mut out,
            "string",
            a.string
                .map_or_else(|| "none".to_owned(), |value| value.to_string()),
            b.string
                .map_or_else(|| "none".to_owned(), |value| value.to_string()),
        );
    }
    if a.fret != b.fret {
        push(
            &mut out,
            "fret",
            a.fret
                .map_or_else(|| "none".to_owned(), |value| value.to_string()),
            b.fret
                .map_or_else(|| "none".to_owned(), |value| value.to_string()),
        );
    }
    if a.kind != b.kind {
        push(
            &mut out,
            "kind",
            note_kind_text(a.kind).to_owned(),
            note_kind_text(b.kind).to_owned(),
        );
    }
    push(
        &mut out,
        "tie",
        yes_no(a.kind == NoteKind::Tie),
        yes_no(b.kind == NoteKind::Tie),
    );
    push(
        &mut out,
        "hammer-on/pull-off",
        yes_no(a.hammer),
        yes_no(b.hammer),
    );
    if a.bend != b.bend {
        push(
            &mut out,
            "bend",
            bend_text(a.bend.as_ref()),
            bend_text(b.bend.as_ref()),
        );
    }
    push(
        &mut out,
        "slides",
        slides_text(&a.slides),
        slides_text(&b.slides),
    );
    if a.harmonic != b.harmonic {
        push(
            &mut out,
            "harmonic",
            harmonic_text(a.harmonic.as_ref()),
            harmonic_text(b.harmonic.as_ref()),
        );
    }
    push(&mut out, "ghost note", yes_no(a.ghost), yes_no(b.ghost));
    push(
        &mut out,
        "highlight",
        highlight_text(a.highlight),
        highlight_text(b.highlight),
    );
    if a.accent != b.accent {
        push(
            &mut out,
            "accent",
            accent_text(a.accent.as_ref()),
            accent_text(b.accent.as_ref()),
        );
    }
    push(
        &mut out,
        "palm mute",
        yes_no(a.palm_mute),
        yes_no(b.palm_mute),
    );
    push(&mut out, "let ring", yes_no(a.let_ring), yes_no(b.let_ring));
    push(&mut out, "staccato", yes_no(a.staccato), yes_no(b.staccato));
    if a.trill != b.trill {
        push(
            &mut out,
            "trill",
            trill_text(a.trill.as_ref()),
            trill_text(b.trill.as_ref()),
        );
    }
    push(
        &mut out,
        "ornament",
        ornament_text(a.ornament),
        ornament_text(b.ornament),
    );
    push(
        &mut out,
        "accidental",
        accidental_text(a.spelling),
        accidental_text(b.spelling),
    );
    if a.tremolo_picking != b.tremolo_picking {
        push(
            &mut out,
            "tremolo picking",
            tremolo_text(a.tremolo_picking.as_ref()),
            tremolo_text(b.tremolo_picking.as_ref()),
        );
    }
    if a.vibrato != b.vibrato {
        push(
            &mut out,
            "vibrato",
            vibrato_text(a.vibrato.as_ref()),
            vibrato_text(b.vibrato.as_ref()),
        );
    }
    if a.grace != b.grace {
        push(
            &mut out,
            "grace note",
            grace_text(a.grace.as_ref()),
            grace_text(b.grace.as_ref()),
        );
    }
    push(
        &mut out,
        "dynamic",
        dynamic_text(a.dynamic),
        dynamic_text(b.dynamic),
    );
    if a.fingers != b.fingers {
        push(
            &mut out,
            "fingering",
            fingers_text(a.fingers),
            fingers_text(b.fingers),
        );
    }
    push(
        &mut out,
        "left-hand tap",
        yes_no(a.left_hand_tap),
        yes_no(b.left_hand_tap),
    );
    push(
        &mut out,
        "string number",
        yes_no(a.string_number),
        yes_no(b.string_number),
    );
    out
}
