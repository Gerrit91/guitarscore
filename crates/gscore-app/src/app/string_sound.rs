//! The knobs of the modelled strings and of the chain's blocks, as the Sound chain window
//! shows them: round knobs with their name and value under them, the details on hover.

use egui::{Align2, FontId, Sense, Stroke, Vec2, pos2, vec2};
use gscore_guitar::ranges;
use gscore_play::StringKind;

use crate::app::style;
use crate::settings::{PickupSetting, StringSound};
use gscore_sound_state::labels as knobs;

/// The space one knob takes: the knob, its name and its value.
pub(super) const CELL: Vec2 = vec2(78.0, 60.0);
/// The knob's radius and where its centre sits in the cell.
const RADIUS: f32 = 13.0;
const CENTRE_Y: f32 = 16.0;

pub(super) use gscore_sound_state::labels::kind_name;

/// Knobs to mark in one colour while drawing (the diff's sound view: a changed knob red on
/// the old side, green on the new), by the names under them.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct KnobMarks {
    /// The names of the knobs to mark, as [`knobs`] labels them.
    pub(super) names: Vec<String>,
    /// Their colour.
    pub(super) color: egui::Color32,
}

fn knob_marks_id() -> egui::Id {
    egui::Id::unique("gscore_knob_marks")
}

fn knob_marks_hit_id() -> egui::Id {
    egui::Id::unique("gscore_knob_marks_hit")
}

/// Whether a knob [`with_knob_marks`] marks was drawn since the last call (which clears
/// it): the diff draws a strings tab only where a changed knob is.
pub(super) fn take_marked_knob_drawn(ui: &egui::Ui) -> bool {
    ui.data_mut(|data| data.remove_temp::<bool>(knob_marks_hit_id()))
        .unwrap_or(false)
}

/// Draws `add` with the knobs `marks` names marked in its colour.
pub(super) fn with_knob_marks<R>(
    ui: &mut egui::Ui,
    marks: KnobMarks,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    ui.data_mut(|data| data.insert_temp(knob_marks_id(), marks));
    let result = add(ui);
    ui.data_mut(|data| data.remove::<KnobMarks>(knob_marks_id()));
    result
}

/// What a knob did this frame.
#[derive(Default, Clone, Copy)]
pub(super) struct KnobEdit {
    /// The value moved.
    pub(super) changed: bool,
    /// A drag ended (for a value that is rebuilt when it is let go).
    pub(super) released: bool,
}

/// A round knob: drag up or down (or use the arrow keys) to turn it, double-click for the
/// default. Its name and its value are under it, the explanation on hover. `logarithmic`
/// spreads frequencies (and other wide ranges) evenly.
#[allow(clippy::too_many_arguments)]
pub(super) fn round_knob(
    ui: &mut egui::Ui,
    value: &mut f32,
    limits: (f32, f32),
    label: &str,
    unit: &str,
    reset: f32,
    logarithmic: bool,
    tip: &str,
) -> KnobEdit {
    knob(ui, value, limits, label, unit, reset, logarithmic, tip, &[])
}

/// A round knob that clicks from one of `names` to the next: `index` is the one chosen,
/// `reset` the one a double-click goes back to. A name can be typed too.
pub(super) fn stepped_knob(
    ui: &mut egui::Ui,
    index: &mut usize,
    names: &[&str],
    label: &str,
    reset: usize,
    tip: &str,
) -> KnobEdit {
    let mut value = *index as f32;
    let limits = (0.0, names.len().saturating_sub(1).max(1) as f32);
    let edit = knob(
        ui,
        &mut value,
        limits,
        label,
        "",
        reset as f32,
        false,
        tip,
        names,
    );
    if edit.changed {
        *index = value.round() as usize;
    }
    edit
}

/// [`round_knob`], in steps called `names` unless there are none.
#[allow(clippy::too_many_arguments)]
fn knob(
    ui: &mut egui::Ui,
    value: &mut f32,
    limits: (f32, f32),
    label: &str,
    unit: &str,
    reset: f32,
    logarithmic: bool,
    tip: &str,
    names: &[&str],
) -> KnobEdit {
    let (low, high) = limits;
    let shown = |value: f32| match names.get(value.round() as usize) {
        Some(name) => (*name).to_owned(),
        None => value_text(value, unit),
    };
    let fraction = |value: f32| -> f32 {
        let share = if logarithmic {
            (value.max(low).ln() - low.ln()) / (high.ln() - low.ln())
        } else {
            (value - low) / (high - low)
        };
        share.clamp(0.0, 1.0)
    };
    let to_value = |fraction: f32| -> f32 {
        let value = if logarithmic {
            (low.ln() + (fraction.clamp(0.0, 1.0)) * (high.ln() - low.ln())).exp()
        } else {
            low + fraction.clamp(0.0, 1.0) * (high - low)
        };
        let value = value.clamp(low, high);
        if names.is_empty() {
            value
        } else {
            value.round()
        }
    };
    let tokens = style::tokens(ui);
    let (rect, _) = ui.allocate_exact_size(CELL, Sense::hover());
    // The knob itself (its circle and name) and, under it, its value: two separate
    // targets, so clicking the value opens the field instead of turning the knob.
    let knob_area = egui::Rect::from_min_max(
        rect.min,
        pos2(rect.right(), rect.top() + CENTRE_Y + RADIUS + 12.0),
    );
    let value_rect = egui::Rect::from_center_size(
        pos2(rect.center().x, rect.top() + CENTRE_Y + RADIUS + 18.0),
        vec2(CELL.x - 6.0, 13.0),
    );
    let response = ui.interact(
        knob_area,
        ui.scope_id().with(("knob", label)),
        Sense::click_and_drag(),
    );
    let hover = if names.is_empty() {
        format!("{label}: {}{unit}\n{tip}", value_text(*value, unit))
    } else {
        format!("{label}: {}\n{tip}", shown(*value))
    };
    let response = response.on_hover_text(hover);
    if response.clicked() && !response.double_clicked() {
        response.request_focus();
    }
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(label);
        node.set_role(egui::Role::Slider);
        node.set_min_numeric_value(f64::from(low));
        node.set_max_numeric_value(f64::from(high));
        node.set_numeric_value(f64::from(*value));
        if !names.is_empty() {
            node.set_value(shown(*value));
        }
    });
    let mut edit = KnobEdit::default();
    if response.double_clicked() {
        if (*value - reset).abs() > f32::EPSILON {
            *value = reset;
            edit.changed = true;
        }
        edit.released = true;
    } else if response.dragged() {
        // Up turns it up; 240 px of movement cover the range. Where the drag has
        // got to is kept apart from the value: a knob in steps (a count) rounds its value,
        // and small movements added to the rounded value would never reach the next step.
        let drag_id = response.id.with("drag_share");
        let movement = ui.input(|input| {
            let delta = input.pointer.delta();
            -delta.y
        });
        let start = if response.drag_started() {
            None
        } else {
            ui.ctx().data(|data| data.get_temp::<f32>(drag_id))
        };
        let share = (start.unwrap_or_else(|| fraction(*value)) + movement / 240.0).clamp(0.0, 1.0);
        ui.ctx().data_mut(|data| data.insert_temp(drag_id, share));
        let new = to_value(share);
        if (new - *value).abs() > f32::EPSILON {
            *value = new;
            edit.changed = true;
        }
    }
    if response.drag_stopped() {
        edit.released = true;
        ui.ctx()
            .data_mut(|data| data.remove::<f32>(response.id.with("drag_share")));
    }
    // The knob: a faint disc, its arc filled from the minimum, and a pointer.
    let centre = pos2(rect.center().x, rect.top() + CENTRE_Y);
    let painter = ui.painter();
    // A marked knob (a changed value in the diff) stands on a wash of its colour, ringed.
    if let Some(marks) = ui.data(|data| data.get_temp::<KnobMarks>(knob_marks_id()))
        && marks.names.iter().any(|name| name == label)
    {
        ui.data_mut(|data| data.insert_temp(knob_marks_hit_id(), true));
        // The wash reaches past the ring above the knob and below its value.
        let ring = RADIUS + 2.0;
        let wash = egui::Rect::from_min_max(
            pos2(rect.left() + 1.0, centre.y - ring - 3.0),
            pos2(rect.right() - 1.0, rect.bottom() + 1.0),
        );
        painter.rect_filled(wash, 5.0, marks.color.gamma_multiply(0.18));
        painter.circle_stroke(centre, ring, Stroke::new(2.0, marks.color));
    }
    painter.circle_filled(centre, RADIUS, tokens.control);
    painter.circle_stroke(centre, RADIUS, Stroke::new(1.0, tokens.line));
    let angle = |share: f32| (share * 270.0 - 135.0).to_radians() - std::f32::consts::FRAC_PI_2;
    let at = fraction(*value);
    if at > 0.001 {
        let steps = 12;
        let points: Vec<egui::Pos2> = (0..=steps)
            .map(|step| {
                let turn = at * (step as f32) / (steps as f32);
                centre + Vec2::angled(angle(turn)) * (RADIUS - 1.5)
            })
            .collect();
        painter.add(egui::Shape::line(points, Stroke::new(2.0, tokens.accent)));
    }
    painter.line_segment(
        [centre, centre + Vec2::angled(angle(at)) * (RADIUS - 3.0)],
        Stroke::new(1.5, tokens.accent),
    );
    // Its name under it, and its value: clicking the value opens a field to type one.
    painter.text(
        pos2(rect.center().x, rect.top() + CENTRE_Y + RADIUS + 3.0),
        Align2::CENTER_TOP,
        label,
        FontId::proportional(9.0),
        tokens.text_weak,
    );
    let edit_id = response.id.with("typed_value");
    // Kept across frames (a temp value would be dropped at the end of each).
    let mut typing: Option<(String, bool)> = ui.ctx().data_mut(|data| data.get_persisted(edit_id));
    if let Some((text, focused)) = typing.as_mut() {
        let field = ui.put(
            value_rect,
            egui::TextEdit::singleline(text)
                .font(FontId::proportional(9.0))
                .align(Align2::CENTER_CENTER)
                .margin(egui::Margin::symmetric(1, 0)),
        );
        ui.ctx().accesskit_node_builder(field.id, |node| {
            node.set_label(format!("{label} value"));
        });
        let had_focus = *focused;
        if !had_focus {
            field.request_focus();
            *focused = true;
        }
        let done = ui.input(|input| input.key_pressed(egui::Key::Enter));
        let cancel = ui.input(|input| input.key_pressed(egui::Key::Escape));
        if cancel {
            typing = None;
        } else if done || (had_focus && field.lost_focus()) {
            let typed = text.trim();
            let new = if names.is_empty() {
                let number = typed.replace(',', ".").parse::<f32>().ok();
                number.map(|number| number.clamp(low, high))
            } else {
                let named = |name: &&str| name.eq_ignore_ascii_case(typed);
                names.iter().position(named).map(|index| index as f32)
            };
            if let Some(new) = new
                && (new - *value).abs() > f32::EPSILON
            {
                *value = new;
                edit.changed = true;
            }
            typing = None;
        }
    } else {
        let value_response = ui
            .interact(value_rect, response.id.with("value"), Sense::click())
            .on_hover_text("Click to type a value");
        ui.ctx().accesskit_node_builder(value_response.id, |node| {
            node.set_label(format!("{label} value"));
        });
        ui.painter().text(
            pos2(rect.center().x, rect.top() + CENTRE_Y + RADIUS + 14.0),
            Align2::CENTER_TOP,
            shown(*value),
            FontId::proportional(9.0),
            tokens.text,
        );
        if value_response.clicked() {
            let text = if names.is_empty() {
                format!("{value:.2}")
            } else {
                shown(*value)
            };
            typing = Some((text, false));
        }
    }
    if let Some(typing) = typing {
        ui.ctx()
            .data_mut(|data| data.insert_persisted(edit_id, typing));
    } else {
        ui.ctx()
            .data_mut(|data| data.remove::<(String, bool)>(edit_id));
    }
    edit
}

/// A value as the knob shows it: two decimals (frequencies none), with its unit.
fn value_text(value: f32, unit: &str) -> String {
    if unit.trim() == "Hz" {
        format!("{value:.0}{unit}")
    } else {
        format!("{value:.2}{unit}")
    }
}

/// The groups of a string sound's knobs, each on a tab of its own (all of them at once
/// made the window too tall).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub(super) enum StringsTab {
    /// Which strings play the track: nylon, steel, electric or bass (shown first).
    #[default]
    Kind,
    /// The picking hand: pick position, hardness, roundness, pick noise, attack pitch and
    /// palm mute.
    Strike,
    String,
    Pickup,
    Output,
}

impl StringsTab {
    pub(super) const ALL: [StringsTab; 5] = [
        StringsTab::Kind,
        StringsTab::Strike,
        StringsTab::String,
        StringsTab::Pickup,
        StringsTab::Output,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            StringsTab::Kind => "Kind",
            StringsTab::Strike => knobs::PLUCK,
            StringsTab::String => "String",
            StringsTab::Pickup => knobs::PICKUP,
            StringsTab::Output => knobs::OUTPUT,
        }
    }

    fn tip(self) -> &'static str {
        match self {
            StringsTab::Kind => {
                "Which strings play the track (nylon, steel, electric or bass) and how they are struck"
            }
            StringsTab::Strike => {
                "The picking hand: where and how hard it strikes, the pick's noise and the palm"
            }
            StringsTab::String => "How the string rings: sustain, brilliance and stiffness",
            StringsTab::Pickup => "A magnetic pickup and where it sits",
            StringsTab::Output => "What the bridge passes, the tone and the level",
        }
    }
}

/// The knobs of one kind of string: the group of the chosen tab (`tab`, which the tabs on
/// top change; the Kind tab's choice is the caller's). With `recorded` plucks playing the
/// picked notes, the knobs those ignore are greyed, with a note why. Returns whether any
/// moved.
pub(super) fn sound_knobs(
    ui: &mut egui::Ui,
    sound: &mut StringSound,
    tab: &mut StringsTab,
    recorded: bool,
) -> bool {
    let mut changed = false;
    let items: Vec<(&str, &str, &str, bool)> = StringsTab::ALL
        .iter()
        .map(|candidate| (candidate.label(), candidate.label(), candidate.tip(), true))
        .collect();
    let chosen = StringsTab::ALL
        .iter()
        .position(|candidate| *candidate == *tab)
        .unwrap_or(0);
    if let Some(index) = super::tiles::segments_with_tips_enabled(ui, &items, chosen)
        && let Some(candidate) = StringsTab::ALL.get(index)
    {
        *tab = *candidate;
    }
    ui.add_space(4.0);
    let tab = *tab;
    if tab == StringsTab::Strike {
        if recorded {
            // Recorded plucks bring their own strike: the picking knobs shape only what is
            // still computed, so they are shown greyed apart from the palm's.
            recorded_note(ui, RECORDED_STRIKE_NOTE);
            knob_row(ui, false, |ui| changed |= strike_knobs(ui, sound));
            knob_row(ui, true, |ui| changed |= palm_knobs(ui, sound));
        } else {
            knob_row(ui, true, |ui| {
                changed |= strike_knobs(ui, sound);
                changed |= palm_knobs(ui, sound);
            });
        }
    }
    group(ui, tab, StringsTab::String, |ui| {
        changed |= round_knob(
            ui,
            &mut sound.sustain,
            ranges::SUSTAIN,
            knobs::SUSTAIN,
            " s",
            9.0,
            true,
            "How long a ringing note takes to die away (60 dB) at the low A string's pitch.",
        )
        .changed;
        changed |= round_knob(
            ui,
            &mut sound.sustain_exponent,
            ranges::SUSTAIN_EXPONENT,
            knobs::SHORTER_WHEN_HIGH,
            "",
            0.2,
            false,
            "How much shorter higher notes ring: 0 the same as low ones, 1 much shorter.",
        )
        .changed;
        changed |= round_knob(
            ui,
            &mut sound.brilliance,
            ranges::BRILLIANCE,
            knobs::BRILLIANCE,
            " s",
            1.8,
            true,
            "How long the high overtones (around 2 kHz) ring, on every string alike: short \
             is mellow, long is bright and metallic.",
        )
        .changed;
        let mut treble = sound.treble_corner.unwrap_or(0.0);
        if round_knob(
            ui,
            &mut treble,
            ranges::TREBLE_CORNER,
            knobs::TREBLE_CORNER,
            " Hz",
            1_200.0,
            false,
            "Above this the overtones ring about as long as the brilliance's, as on a real \
             string, so the top stays alive after the pick. 0: the higher, the sooner they \
             die (dull soon after the attack).",
        )
        .changed
        {
            sound.treble_corner = Some(treble);
            changed = true;
        }
        changed |= round_knob(
            ui,
            &mut sound.stiffness,
            ranges::STIFFNESS,
            knobs::STIFFNESS,
            "",
            -0.5,
            false,
            "A stiff string's high overtones run sharp: closer to -0.6 is more metallic and \
             bell-like, 0 is an ideal string. Only while the inharmonicity is 0.",
        )
        .changed;
        // Shown in units of 1e-4, where a guitar's values lie (about 0.2 to 2).
        let mut inharmonicity = sound.inharmonicity.unwrap_or(0.0) * 1e4;
        if round_knob(
            ui,
            &mut inharmonicity,
            (ranges::INHARMONICITY.0 * 1e4, ranges::INHARMONICITY.1 * 1e4),
            knobs::INHARMONICITY,
            "",
            1.0,
            false,
            "How far a real string's overtones run sharp (its coefficient B, in 1/10 000, of \
             an open string at 110 Hz): lower and fretted notes get more, as on a guitar. \
             Measured on an electric guitar: about 1. 0 leaves it to the stiffness knobs \
             below.",
        )
        .changed
        {
            sound.inharmonicity = Some(inharmonicity / 1e4);
            changed = true;
        }
        let mut fretted = sound.fretted_sustain.unwrap_or(1.0);
        if round_knob(
            ui,
            &mut fretted,
            ranges::FRETTED_SUSTAIN,
            knobs::FRETTED_SUSTAIN,
            "",
            0.6,
            false,
            "How long a fretted note rings against an open string at the same pitch (the \
             fingertip takes energy out of the string): 1 the same, 0.6 as measured.",
        )
        .changed
        {
            sound.fretted_sustain = Some(fretted);
            changed = true;
        }
        let mut stages = f32::from(sound.stiffness_stages);
        let limits = (
            ranges::STIFFNESS_STAGES.0 as f32,
            ranges::STIFFNESS_STAGES.1 as f32,
        );
        if round_knob(
            ui,
            &mut stages,
            limits,
            knobs::STIFFNESS_STRENGTH,
            "",
            3.0,
            false,
            "How many times the stiffness is applied (0 to 4).",
        )
        .changed
        {
            sound.stiffness_stages = stages.round().clamp(limits.0, limits.1) as u8;
            changed = true;
        }
        changed |= round_knob(
            ui,
            &mut sound.second,
            ranges::SECOND,
            knobs::SECOND_VIBRATION,
            "",
            0.5,
            false,
            "A real string also vibrates in a second direction that decays faster; together \
             they beat and give a long note its living, two-stage decay. 0 is one perfectly \
             even vibration (more synthetic).",
        )
        .changed;
        changed |= round_knob(
            ui,
            &mut sound.detune,
            ranges::DETUNE,
            knobs::DETUNE,
            " ct",
            1.5,
            false,
            "How far the second vibration is detuned: the speed of the beating.",
        )
        .changed;
    });
    group(ui, tab, StringsTab::Pickup, |ui| {
        changed |= pickup_knobs(ui, sound)
    });
    // Not "Tone": that is the saved tones' word in the same window.
    if tab == StringsTab::Output {
        // Recorded plucks play through neutral filters (the recording carries the colour):
        // the tone filter and the low cut shape only the computed notes then.
        if recorded {
            recorded_note(ui, RECORDED_OUTPUT_NOTE);
            knob_row(ui, true, |ui| {
                changed |= bridge_knob(ui, sound);
                changed |= level_knob(ui, sound);
            });
            knob_row(ui, false, |ui| changed |= output_filter_knobs(ui, sound));
        } else {
            knob_row(ui, true, |ui| {
                changed |= bridge_knob(ui, sound);
                changed |= output_filter_knobs(ui, sound);
                changed |= level_knob(ui, sound);
            });
        }
    }
    changed
}

/// The Bridge knob; whether it moved.
fn bridge_knob(ui: &mut egui::Ui, sound: &mut StringSound) -> bool {
    round_knob(
        ui,
        &mut sound.bridge,
        ranges::BRIDGE,
        knobs::BRIDGE,
        "",
        0.85,
        false,
        "How much of what is heard is the force the string puts on the bridge (or a \
         magnetic pickup's signal) rather than its swing: 0 full and round, 1 lean in \
         the lows like a real guitar. Takes away the synth-bass character of low notes.",
    )
    .changed
}

/// The output's low cut and tone filter (its frequency and resonance); whether any moved.
fn output_filter_knobs(ui: &mut egui::Ui, sound: &mut StringSound) -> bool {
    let mut changed = false;
    changed |= round_knob(
        ui,
        &mut sound.low_cut,
        ranges::LOW_CUT,
        knobs::LOW_CUT,
        " Hz",
        110.0,
        true,
        "The body or pickup barely passes the lowest frequencies: below this they are \
         rolled off.",
    )
    .changed;
    changed |= round_knob(
        ui,
        &mut sound.tone,
        ranges::TONE,
        knobs::TONE,
        " Hz",
        16_000.0,
        true,
        "The pickup's or body's tone: overtones above this frequency are rolled off. \
         With a pickup, its coil's resonance: about 3 kHz for a humbucker, 4-5 kHz for a \
         single coil.",
    )
    .changed;
    changed |= round_knob(
        ui,
        &mut sound.resonance,
        ranges::RESONANCE,
        knobs::RESONANCE,
        "",
        1.8,
        false,
        "A peak at the tone frequency, like a pickup's resonance: 0.5 flat, 4 a strong \
         nasal peak.",
    )
    .changed;
    changed
}

/// The strings' level in the mix; whether it moved.
fn level_knob(ui: &mut egui::Ui, sound: &mut StringSound) -> bool {
    round_knob(
        ui,
        &mut sound.level,
        ranges::LEVEL,
        knobs::LEVEL,
        "",
        0.4,
        false,
        "How loud these strings are against the rest of the mix.",
    )
    .changed
}

/// What the Strike tab says while recorded plucks play the picked notes.
const RECORDED_STRIKE_NOTE: &str = "Recorded plucks play the picked notes and the acoustic's \
     muted ones: the greyed knobs shape the remaining computed strikes.";

/// What the Output tab says while recorded plucks play the picked notes.
const RECORDED_OUTPUT_NOTE: &str = "Recorded plucks bring their own tone: the greyed knobs \
     shape only the remaining computed strikes.";

/// A weak note above knobs that do less than usual.
fn recorded_note(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).weak());
    ui.add_space(2.0);
}

/// The picking hand's knobs: where and how hard the pick strikes, its shape and noise.
/// Whether any moved.
fn strike_knobs(ui: &mut egui::Ui, sound: &mut StringSound) -> bool {
    let mut changed = false;
    changed |= round_knob(
        ui,
        &mut sound.pick_position,
        ranges::PICK_POSITION,
        knobs::PICK_POSITION,
        "",
        0.2,
        false,
        "Where the pick strikes, as a share of the string from the bridge: near the \
         bridge is thin and twangy, toward the middle round and hollow.",
    )
    .changed;
    changed |= spot_choice(ui, sound);
    changed |= round_knob(
        ui,
        &mut sound.hardness,
        ranges::HARDNESS,
        knobs::HARDNESS,
        "",
        0.9,
        false,
        "How hard the pick is: a soft thumb (0) to a hard pick (1). Harder strikes are \
         brighter.",
    )
    .changed;
    changed |= round_knob(
        ui,
        &mut sound.softness,
        ranges::SOFTNESS,
        knobs::ROUNDNESS,
        "",
        0.0,
        false,
        "The shape of the strike: a sharp snap (0), bright and buzzy, to a rounded \
         pluck (1), soft. Lower notes sound less synthetic when it is rounder.",
    )
    .changed;
    changed |= round_knob(
        ui,
        &mut sound.pick_noise,
        ranges::PICK_NOISE,
        knobs::PICK_NOISE,
        "",
        0.5,
        false,
        "The pick's click as it slips off the string and the short scrape of its edge: \
         0 none, 1 full. Harder strikes click louder; a soft pick (low hardness) clicks \
         duller and scrapes a little longer.",
    )
    .changed;
    changed |= round_knob(
        ui,
        &mut sound.attack_pitch,
        ranges::ATTACK_PITCH,
        knobs::ATTACK_PITCH,
        " ct",
        4.0,
        false,
        "How sharp a hard pluck starts, in cents: the string's tension rises with its \
         swing and settles within about 50 ms. Softer plucks start less sharp.",
    )
    .changed;
    changed
}

/// The palm's knobs, which shape palm mutes and dead notes whatever strikes the picked
/// notes. Whether any moved.
fn palm_knobs(ui: &mut egui::Ui, sound: &mut StringSound) -> bool {
    let mut changed = false;
    changed |= round_knob(
        ui,
        &mut sound.palm_mute,
        ranges::PALM_MUTE,
        knobs::PALM_MUTE,
        "",
        0.5,
        false,
        "How hard the palm mutes, for palm-muted notes only: light (0), the hand right \
         at the bridge, the note rings on and keeps some brightness; heavy (1), the hand \
         further onto the strings, a short, dark, tight chug.",
    )
    .changed;
    let mut palm_bridge = sound.palm_bridge.unwrap_or(sound.bridge);
    if round_knob(
        ui,
        &mut palm_bridge,
        ranges::BRIDGE,
        knobs::PALM_BRIDGE,
        "",
        0.93,
        false,
        "The Bridge knob for palm-muted and dead notes, on strings with a pickup, at \
         the same loudness: higher is a leaner, harder chug. The same as Bridge: as \
         ringing notes.",
    )
    .changed
    {
        sound.palm_bridge = Some(palm_bridge);
        changed = true;
    }
    changed
}

/// What each pickup is, for its tooltip.
fn pickup_tip(pickup: PickupSetting) -> &'static str {
    match pickup {
        PickupSetting::Unset | PickupSetting::None => {
            "No magnetic pickup: the string is heard at the bridge, as an acoustic guitar's \
             body hears it."
        }
        PickupSetting::SingleCoil => {
            "One coil: clear, bright and glassy. Sets Tone and Resonance to its coil's peak \
             (4.5 kHz)."
        }
        PickupSetting::Humbucker => {
            "Two coils side by side: fatter and darker, the classic rock sound. Sets Tone and \
             Resonance to its coils' peak (3 kHz)."
        }
    }
}

/// The pickup: which kind (choosing one sets the tone filter to its coil's resonance) and
/// where it sits; whether anything changed.
fn pickup_knobs(ui: &mut egui::Ui, sound: &mut StringSound) -> bool {
    let mut changed = false;
    let items: Vec<(&str, &str, &str, bool)> = PickupSetting::CHOICES
        .iter()
        .map(|(pickup, label)| (*label, *label, pickup_tip(*pickup), true))
        .collect();
    let chosen = PickupSetting::CHOICES
        .iter()
        .position(|(pickup, _)| {
            sound.pickup == *pickup
                || (*pickup == PickupSetting::None && sound.pickup == PickupSetting::Unset)
        })
        .unwrap_or(0);
    if let Some(index) = super::tiles::segments_with_tips_vertical(ui, &items, chosen)
        && let Some((pickup, _)) = PickupSetting::CHOICES.get(index).copied()
    {
        sound.pickup = pickup;
        match pickup {
            PickupSetting::SingleCoil => (sound.tone, sound.resonance) = (4_500.0, 2.2),
            PickupSetting::Humbucker => (sound.tone, sound.resonance) = (3_000.0, 1.8),
            PickupSetting::None | PickupSetting::Unset => {}
        }
        changed = true;
    }
    if matches!(sound.pickup, PickupSetting::None | PickupSetting::Unset) {
        return changed;
    }
    ui.add_space(8.0);
    changed |= round_knob(
        ui,
        &mut sound.pickup_position,
        ranges::PICKUP_POSITION,
        knobs::PICKUP_POSITION,
        "",
        gscore_guitar::pickup_positions::BRIDGE,
        false,
        "Where the pickup sits, as a share of the string from the bridge: close to the \
         bridge (0.09) nasal and biting, in the middle (0.17) hollow, at the neck (0.26) \
         round and warm.",
    )
    .changed;
    const PLACES: [(&str, f32); 3] = [
        (knobs::BRIDGE, gscore_guitar::pickup_positions::BRIDGE),
        ("Middle", gscore_guitar::pickup_positions::MIDDLE),
        ("Neck", gscore_guitar::pickup_positions::NECK),
    ];
    let items: Vec<(&str, &str, &str, bool)> = PLACES
        .iter()
        .map(|(label, _)| {
            (
                *label,
                *label,
                if *label == "Bridge" {
                    "The pickup at the bridge: nasal and biting"
                } else if *label == "Middle" {
                    "The pickup in the middle: hollow"
                } else {
                    "The pickup at the neck: round and warm"
                },
                true,
            )
        })
        .collect();
    let chosen = PLACES
        .iter()
        .position(|(_, position)| (sound.pickup_position - position).abs() < 1e-3)
        .unwrap_or(0);
    if let Some(index) = super::tiles::segments_with_tips_vertical(ui, &items, chosen)
        && let Some((_, position)) = PLACES.get(index)
    {
        sound.pickup_position = *position;
        changed = true;
    }
    ui.add_space(8.0);
    let mut blend = sound.pickup_blend.unwrap_or(0.0);
    if round_knob(
        ui,
        &mut blend,
        ranges::PICKUP_BLEND,
        knobs::PICKUP_BLEND,
        "",
        0.0,
        false,
        "How much of a second pickup is heard: 0 the first alone, 0.5 both equally (a bass \
         with both pickups on, a guitar's middle switch position), 1 the second alone.",
    )
    .changed
    {
        sound.pickup_blend = Some(blend);
        changed = true;
    }
    if blend > 0.0 {
        let mut second = sound
            .second_pickup
            .unwrap_or(gscore_guitar::pickup_positions::NECK);
        if round_knob(
            ui,
            &mut second,
            ranges::PICKUP_POSITION,
            knobs::SECOND_PICKUP,
            "",
            gscore_guitar::pickup_positions::NECK,
            false,
            "Where the second pickup sits, as a share of the string from the bridge. Two \
             pickups together cancel the overtones they hear half a wave apart: hollow and \
             scooped.",
        )
        .changed
        {
            sound.second_pickup = Some(second);
            changed = true;
        }
    }
    changed
}

/// The instrument the recorded plucks of strings of `kind` were played on.
fn instrument(kind: StringKind) -> gscore_guitar::GuitarModel {
    match kind {
        StringKind::Nylon => gscore_guitar::GuitarModel::Nylon,
        StringKind::Steel => gscore_guitar::GuitarModel::Steel,
        StringKind::Electric => gscore_guitar::GuitarModel::Electric,
        StringKind::Bass => gscore_guitar::GuitarModel::Bass,
    }
}

/// The strikes strings of `kind` can play: the recorded ones there are for that
/// instrument (fingers, pick), then the computed strike.
pub(super) fn strikes(kind: StringKind) -> Vec<gscore_guitar::PluckStyle> {
    use gscore_guitar::PluckStyle;
    let model = instrument(kind);
    PluckStyle::ALL
        .into_iter()
        .filter(|style| *style == PluckStyle::Computed || style.set(model).is_some())
        .collect()
}

/// The strike `sound` plays as strings of `kind`: its own choice (a recorded one there is
/// no recording of plays the computed strike), else the kind's own.
pub(super) fn strike_of(sound: &StringSound, kind: StringKind) -> gscore_guitar::PluckStyle {
    let style = sound.pluck.map_or_else(
        || gscore_audio::default_string_model(kind).pluck,
        crate::settings::PluckSetting::style,
    );
    if style.set(instrument(kind)).is_some() {
        style
    } else {
        gscore_guitar::PluckStyle::Computed
    }
}

/// The Kind tab's table of strikes for strings of `kind`: the recorded plucks of that
/// instrument and the computed strike, the one played highlighted. Whether it changed.
pub(super) fn strike_table(ui: &mut egui::Ui, kind: StringKind, sound: &mut StringSound) -> bool {
    use gscore_guitar::PluckStyle;
    let current = strike_of(sound, kind);
    let name = kind_name(kind);
    let rows: Vec<(PluckStyle, String, &str, &str)> = strikes(kind)
        .into_iter()
        .map(|style| match style {
            PluckStyle::Finger => (
                style,
                format!("{name} \u{b7} fingers"),
                "recorded",
                "Each picked note is set going by a real pluck with the fingers, recorded on \
                 this instrument. Acoustic palm mutes and dead notes use them too; \
                 harmonics and electric/bass palm mutes and dead notes are computed.",
            ),
            PluckStyle::Pick => (
                style,
                format!("{name} \u{b7} pick"),
                "recorded",
                "Each picked note is set going by a real pluck with a pick, recorded on this \
                 instrument. Acoustic palm mutes and dead notes use them too; harmonics \
                 and electric/bass palm mutes and dead notes are computed.",
            ),
            PluckStyle::Computed => (
                style,
                "Computed".to_owned(),
                "Strike tab",
                "The strike is computed from the Strike tab's knobs: where and how hard it \
                 strikes, its roundness and the pick's noise.",
            ),
        })
        .collect();
    ui.label(egui::RichText::new("Variants").strong());
    let mut picked = None;
    // A few rows at most: the table's surface without its scrolling (the window would
    // squeeze a scrolling table to one row).
    egui::Frame::new()
        .fill(ui.visuals().extreme_bg_color)
        .corner_radius(3.0)
        .inner_margin(2)
        .show(ui, |ui| {
            for (style, label, detail, hint) in &rows {
                let row = super::table::Row {
                    label,
                    detail: Some(detail),
                    swatch: None,
                    symbol: None,
                    selected: *style == current,
                    draggable: false,
                    accessible: label,
                    hint,
                    reserve_right: 0.0,
                    check: None,
                };
                let (_, response) = super::table::row(ui, &row);
                if response.clicked() && *style != current {
                    picked = Some(*style);
                }
            }
        });
    if rows.len() == 1 {
        ui.label(
            egui::RichText::new(format!(
                "There are no recorded plucks of the {} yet.",
                name.to_lowercase()
            ))
            .weak(),
        );
    }
    match picked {
        Some(style) => {
            sound.pluck = Some(style.into());
            true
        }
        None => false,
    }
}

/// Whether the pick and the pickups stay where they are on the instrument as a fret
/// shortens the string; whether it changed.
fn spot_choice(ui: &mut egui::Ui, sound: &mut StringSound) -> bool {
    let items: [(&str, &str, &str, bool); 2] = [
        (
            knobs::FIXED_SPOTS,
            knobs::FIXED_SPOTS,
            "The pick and the pickups stay where they are on the instrument: a fretted note \
             is picked and heard further along its shorter string, as on a real one",
            true,
        ),
        (
            knobs::MOVING_SPOTS,
            knobs::MOVING_SPOTS,
            "The pick and the pickups move with the fret: every note is picked and heard at \
             the same share of its string",
            true,
        ),
    ];
    let fixed = sound.fixed_spots.unwrap_or(false);
    match super::tiles::segments_with_tips_vertical(ui, &items, usize::from(!fixed)) {
        Some(index) if (index == 0) != fixed => {
            sound.fixed_spots = Some(index == 0);
            true
        }
        _ => false,
    }
}

/// A row of knobs, drawn only while its tab (`this`) is the one `shown`.
fn group(ui: &mut egui::Ui, shown: StringsTab, this: StringsTab, add: impl FnOnce(&mut egui::Ui)) {
    if shown != this {
        return;
    }
    knob_row(ui, true, add);
}

/// A wrapped row of knobs, greyed (and not to be turned) unless `enabled`.
fn knob_row(ui: &mut egui::Ui, enabled: bool, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal_wrapped(|ui| {
        if !enabled {
            ui.disable();
        }
        ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
        add(ui);
    });
    ui.add_space(2.0);
}
