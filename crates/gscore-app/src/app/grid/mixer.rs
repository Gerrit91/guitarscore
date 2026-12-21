//! Mixer widgets for a track row: a pan knob and the geometry the volume slider, mute and
//! solo buttons share. (The volume slider itself is egui's slider, placed by the row.)

use egui::{Align2, Color32, FontId, Rect, RichText, Sense, Stroke, Vec2, pos2};

/// The x range the mixer controls get in a track row.
pub(super) fn controls_rect(row: Rect) -> Rect {
    Rect::from_min_max(
        pos2(row.right() - 252.0, row.top()),
        pos2(row.right() - 18.0, row.bottom()),
    )
}

/// Room at the left end of a row's controls for its sound chain's stomp box.
const STOMP_ROOM: f32 = 20.0;
/// Width and height of a row's stomp box.
const STOMP_SIZE: f32 = 18.0;

/// The sound chain's stomp box in a track row, left of the mute and solo buttons.
pub(super) fn stomp_rect(row: Rect) -> Rect {
    Rect::from_min_size(
        pos2(
            controls_rect(row).left() + 1.0,
            row.center().y - STOMP_SIZE / 2.0,
        ),
        Vec2::splat(STOMP_SIZE),
    )
}

/// Width and height of a row's mute or solo button: wide enough for the button's own
/// padding, so the two stand side by side like a mixer strip's.
const TOGGLE_SIZE: Vec2 = Vec2::new(24.0, 18.0);

/// The mute button's slot in a row (track rows and the master row share it, so the
/// buttons form one column).
pub(super) fn mute_rect(row: Rect) -> Rect {
    Rect::from_min_size(
        pos2(
            controls_rect(row).left() + STOMP_ROOM,
            row.center().y - TOGGLE_SIZE.y / 2.0,
        ),
        TOGGLE_SIZE,
    )
}

/// The solo button's slot in a row, right of [`mute_rect`] with a small gap.
pub(super) fn solo_rect(row: Rect) -> Rect {
    mute_rect(row).translate(Vec2::new(TOGGLE_SIZE.x + 2.0, 0.0))
}

/// The volume slider's slot in a row: right of the solo button, with a small gap, so the
/// fader's rail (which starts at the slot's left edge) never lies over it.
pub(super) fn volume_rect(row: Rect) -> Rect {
    Rect::from_min_size(
        pos2(solo_rect(row).right() + 2.0, row.center().y - 8.0),
        Vec2::new(66.0, 16.0),
    )
}

/// The decibel readout between the volume slider and the pan knob.
pub(super) fn db_rect(row: Rect) -> Rect {
    let controls = controls_rect(row);
    Rect::from_min_size(
        pos2(controls.left() + STOMP_ROOM + 154.0, row.center().y - 8.0),
        Vec2::new(38.0, 16.0),
    )
}

/// The pan knob's slot in a row.
pub(super) fn pan_rect(row: Rect) -> Rect {
    let controls = controls_rect(row);
    Rect::from_center_size(
        pos2(controls.left() + STOMP_ROOM + 200.0, row.center().y),
        Vec2::splat(16.0),
    )
}

/// The small activity indicator to the right of the pan knob.
pub(super) fn activity_rect(row: Rect) -> Rect {
    Rect::from_center_size(
        pos2(row.right() - 13.0, row.center().y),
        Vec2::new(6.0, 14.0),
    )
}

/// How far a color recedes when its track is not heard (muted, or unsoloed while another
/// track is soloed): dark enough to set it apart at a glance, bright enough to stay
/// recognizable as the track's own color.
const SILENT_DIM: f32 = 0.38;

/// [`color`], darkened while its track is silent, so the score and the mixer show at a
/// glance what plays and what does not.
pub(super) fn sounding_color(color: Color32, audible: bool) -> Color32 {
    if audible {
        color
    } else {
        color.gamma_multiply(SILENT_DIM)
    }
}

/// Paints a small green activity bar (the compact form of the mixer meter).
pub(super) fn paint_activity(ui: &egui::Ui, rect: Rect, level: f32) {
    let visuals = ui.visuals();
    ui.painter()
        .rect_filled(rect, 1.0, visuals.extreme_bg_color);
    let level = level.clamp(0.0, 1.0);
    if level <= 0.0 {
        return;
    }
    let filled = Rect::from_min_max(
        pos2(rect.left(), rect.bottom() - rect.height() * level),
        rect.max,
    );
    ui.painter()
        .rect_filled(filled, 1.0, Color32::from_rgb(0x43, 0xA0, 0x47));
}

/// The MIDI volume at which a track plays at full level (0 dB).
pub(crate) const TRACK_UNITY: u8 = 127;
/// The bottom of the meter scale, in dBFS.
pub(super) const FLOOR_DB: f32 = -60.0;

/// The quietest level a fader shows: below it the readout is −∞ (as Guitar Pro's fader,
/// which runs in half-decibel steps down to −36 dB).
pub(super) const VOLUME_FLOOR_DB: f32 = -36.0;

/// The step the readout and the typed levels use, in dB.
const DB_STEP: f32 = 0.5;

/// `db` rounded to the fader's half-decibel step.
fn stepped_db(db: f32) -> f32 {
    (db / DB_STEP).round() * DB_STEP
}

/// The gain in dB of a volume, where `unity` plays at 0 dB: [`TRACK_UNITY`] for a track,
/// [`gscore_model::MASTER_UNITY`] for the master.
///
/// The synthesizer (like the General MIDI recommendation) turns channel volume `v` into an
/// amplitude of `(v / 127)²`, so the gain is `40·log10(v / 127)`: 127 is 0 dB, 64 about
/// −12 dB, 32 about −24 dB. The master multiplies every track's volume by
/// `master / MASTER_UNITY`, which is `40·log10(master / MASTER_UNITY)` dB on top (+4.7 dB at
/// 127, until a track reaches the MIDI maximum).
pub(super) fn db_value(volume: u8, unity: u8) -> f32 {
    if volume == 0 || unity == 0 {
        return f32::NEG_INFINITY;
    }
    40.0 * (f32::from(volume) / f32::from(unity)).log10()
}

/// The volume for a gain in dB (see [`db_value`]), rounded and clamped to 0..=127. Below
/// [`VOLUME_FLOOR_DB`] it is silence.
pub(super) fn volume_from_db(db: f32, unity: u8) -> u8 {
    if db.is_nan() || db == f32::NEG_INFINITY || db < VOLUME_FLOOR_DB {
        return 0;
    }
    let volume = f32::from(unity) * 10.0_f32.powf(db.min(40.0) / 40.0);
    volume.round().clamp(0.0, 127.0) as u8
}

/// The volume slider's look, shared by the grid's rows and the sync strip's media volume:
/// no number beside it (the dB text is drawn or shown in the tooltip), a trailing fill and
/// a rectangular handle.
pub(crate) fn volume_slider<Num: egui::emath::Numeric>(
    value: &mut Num,
    range: std::ops::RangeInclusive<Num>,
) -> egui::Slider<'_> {
    egui::Slider::new(value, range)
        .show_value(false)
        .trailing_fill(true)
        .handle_shape(egui::style::HandleShape::Rect { aspect_ratio: 0.5 })
}

/// How long after a fader's press a second press still counts as a double click (seconds):
/// egui's own window.
const DOUBLE_CLICK: f64 = 0.3;

/// What a row's volume fader did this frame.
pub(super) struct FaderReply {
    /// The slider's response.
    pub(super) response: egui::Response,
    /// This frame's press is the second of a double click (its reset waits for the release).
    pub(super) double: bool,
    /// The double click's reset to `unity` happened: this frame's release.
    pub(super) reset: bool,
}

/// A row's horizontal volume fader, with a double click resetting it to `unity` (0 dB).
///
/// egui's slider senses dragging only, so it reports neither `clicked` nor `double_clicked`:
/// the presses on its slot are counted here instead. The reset is applied on the release of
/// the second click, after the slider itself has drawn that release's value, so it sticks
/// (the slider would otherwise put the clicked value back).
pub(super) fn volume_fader(
    ui: &mut egui::Ui,
    rect: Rect,
    value: &mut u8,
    state: &mut super::strips::MixerState,
    target: usize,
    unity: u8,
) -> FaderReply {
    let response = ui.put(rect, volume_slider(value, 0..=127));
    let pressed = ui.input(|input| {
        input.pointer.button_pressed(egui::PointerButton::Primary)
            && input
                .pointer
                .interact_pos()
                .is_some_and(|at| rect.contains(at))
    });
    let now = ui.input(|input| input.time);
    let double = pressed
        && state
            .last_fader_press
            .is_some_and(|(other, at)| other == target && now - at <= DOUBLE_CLICK);
    if pressed {
        state.last_fader_press = if double { None } else { Some((target, now)) };
    }
    if double {
        state.reset_fader = Some(target);
    }
    let reset = response.drag_stopped() && state.reset_fader == Some(target);
    if reset {
        state.reset_fader = None;
        *value = unity;
    }
    FaderReply {
        response,
        double,
        reset,
    }
}

/// The gain as text: "0.0 dB", "−12.0 dB", "+4.5 dB", "−∞ dB". Half-decibel steps, as
/// Guitar Pro's fader shows them; below [`VOLUME_FLOOR_DB`] it is silence.
pub(crate) fn db_text(volume: u8, unity: u8) -> String {
    let db = db_value(volume, unity);
    if !db.is_finite() || db < VOLUME_FLOOR_DB {
        return "−∞ dB".to_owned();
    }
    let db = stepped_db(db);
    if db > 0.05 {
        format!("+{db:.1} dB")
    } else if db > -0.05 {
        "0.0 dB".to_owned()
    } else {
        format!("−{:.1} dB", -db)
    }
}

/// Paints the gain in decibels beside its slider; highlighted while the slider is dragged.
pub(super) fn paint_db(ui: &egui::Ui, row: Rect, volume: u8, unity: u8, active: bool) {
    let rect = db_rect(row);
    let visuals = ui.visuals();
    if active {
        ui.painter()
            .rect_filled(rect, 3.0, visuals.selection.bg_fill.gamma_multiply(0.25));
    }
    let color = if active {
        visuals.strong_text_color()
    } else {
        visuals.weak_text_color()
    };
    ui.painter().text(
        rect.right_center(),
        Align2::RIGHT_CENTER,
        db_text(volume, unity),
        FontId::proportional(10.0),
        color,
    );
}

/// The decibel field being typed into; shared by the grid rows and the mixer strips.
#[derive(Debug)]
pub(super) struct DbEdit {
    /// Track index, or `usize::MAX` for the master (the strips use other ids too).
    pub(super) target: usize,
    pub(super) text: String,
    pub(super) focused: bool,
}

/// The editable decibel readout; click it to type a level. `editing` is the shared state of
/// the grid's rows and the mixer's strips; `active` highlights it while its slider is
/// dragged. Calls `on_change` once when a typed level is committed.
#[allow(clippy::too_many_arguments)]
pub(super) fn db_field(
    ui: &mut egui::Ui,
    rect: Rect,
    editing: &mut Option<DbEdit>,
    target: usize,
    volume: u8,
    unity: u8,
    active: bool,
    label: &str,
    mut on_change: impl FnMut(u8),
) {
    if editing.as_ref().is_some_and(|edit| edit.target == target) {
        let Some(edit) = editing.as_mut() else {
            return;
        };
        let response = ui.put(
            rect,
            egui::TextEdit::singleline(&mut edit.text)
                .font(FontId::monospace(9.0))
                .desired_width(rect.width()),
        );
        let accessible = format!("{label} in decibels");
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_label(&accessible);
        });
        if !edit.focused {
            response.request_focus();
            // Select the whole level: typing then replaces it, as in any field.
            if let Some(mut state) = egui::text_edit::TextEditState::load(ui.ctx(), response.id) {
                state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::select_all_str(&edit.text)));
                state.store(ui.ctx(), response.id);
            }
            edit.focused = true;
        }
        let escape = ui.input(|input| input.key_pressed(egui::Key::Escape));
        let enter = ui.input(|input| input.key_pressed(egui::Key::Enter));
        if escape {
            *editing = None;
        } else if enter || response.lost_focus() {
            let text = edit.text.trim().replace(',', ".");
            // A typed minus sign may be the Unicode one the readout shows; "dB" is optional.
            let text = text
                .replace('−', "-")
                .trim_end_matches(|c: char| c.is_ascii_alphabetic() || c.is_whitespace())
                .to_owned();
            let db = if text.is_empty() || text.contains("inf") || text.contains('∞') {
                Some(f32::NEG_INFINITY)
            } else {
                text.parse::<f32>().ok().filter(|db| db.is_finite())
            };
            if let Some(db) = db {
                // Above the fader's top is the top; very quiet is silence.
                let new = volume_from_db(db, unity);
                if new != volume {
                    on_change(new);
                }
            }
            *editing = None;
        }
        return;
    }
    if active {
        ui.painter().rect_filled(
            rect,
            3.0,
            ui.visuals().selection.bg_fill.gamma_multiply(0.25),
        );
    }
    let text = db_text(volume, unity);
    let response = ui.put(
        rect,
        egui::Button::new(RichText::new(text).size(9.0)).frame(false),
    );
    let accessible = format!("{label} in decibels");
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(&accessible);
    });
    let response = response.on_hover_text(
        "Click to type a level in dB: half-decibel steps down to −36 dB, then silence",
    );
    if response.clicked() {
        let db = db_value(volume, unity);
        let text = if !db.is_finite() || db < VOLUME_FLOOR_DB {
            "-inf".to_owned()
        } else {
            format!("{:.1}", stepped_db(db))
        };
        *editing = Some(DbEdit {
            target,
            text,
            focused: false,
        });
    }
}

/// What a pan knob asks for: a new value (and whether it continues the current drag), and
/// whether a drag boundary was crossed.
pub(in crate::app) struct PanKnob {
    /// The new pan, and whether the command continues the current drag.
    pub(in crate::app) change: Option<(u8, bool)>,
    /// A drag started or ended: the next command starts a new undo entry.
    pub(in crate::app) boundary: bool,
}

/// Draws a pan knob named `label` for screen readers; a double click centers the pan.
pub(in crate::app) fn pan_knob(
    ui: &mut egui::Ui,
    rect: Rect,
    pan: u8,
    index: usize,
    label: &str,
) -> PanKnob {
    let hover = format!("Pan {} — drag up or down", pan_label(pan));
    knob(ui, rect, pan, ("pan", index), label, &hover, 64, false)
}

/// Draws a reverb or chorus send knob (0 dry to 127), filled up to its value; a double
/// click sets it to `reset`.
pub(in crate::app) fn send_knob(
    ui: &mut egui::Ui,
    rect: Rect,
    value: u8,
    id: (&'static str, usize),
    label: &str,
    what: &str,
    reset: u8,
) -> PanKnob {
    let hover = format!("{what} {value} of 127 — drag up or down (double-click: {reset})");
    knob(ui, rect, value, id, label, &hover, reset, true)
}

/// A round knob over 0-127, dragged up and down. `fill` paints an arc from the minimum up to
/// the value (for amounts); without it only the pointer shows (for pan).
#[allow(clippy::too_many_arguments)]
pub(in crate::app) fn knob(
    ui: &mut egui::Ui,
    rect: Rect,
    value: u8,
    id: (&'static str, usize),
    label: &str,
    hover: &str,
    reset: u8,
    fill: bool,
) -> PanKnob {
    let response = ui.interact(rect, ui.scope_id().with(id), Sense::click_and_drag());
    let boundary = response.drag_started() || response.drag_stopped();
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(label);
        node.set_role(egui::Role::Slider);
        node.set_min_numeric_value(0.0);
        node.set_max_numeric_value(127.0);
        node.set_numeric_value(f64::from(value));
    });
    response.clone().on_hover_text(hover);
    if response.double_clicked() {
        return PanKnob {
            change: (value != reset).then_some((reset, false)),
            boundary: true,
        };
    }
    let mut changed = None;
    if response.dragged() {
        let delta = -ui.input(|input| input.pointer.delta().y);
        let step = (delta / 2.0).round() as i32;
        let new = i32::from(value).saturating_add(step).clamp(0, 127);
        if let Ok(new) = u8::try_from(new)
            && new != value
        {
            changed = Some((new, !response.drag_started()));
        }
    }
    let center = rect.center();
    let radius = rect.width() * 0.5 - 1.0;
    let visuals = ui.visuals();
    ui.painter()
        .circle_filled(center, radius, visuals.faint_bg_color);
    ui.painter()
        .circle_stroke(center, radius, Stroke::new(1.0, visuals.weak_text_color()));
    // -135 degrees (minimum) to +135 degrees (maximum), with 64 pointing up.
    let to_angle = |value: u8| {
        (f32::from(value) / 127.0)
            .mul_add(270.0, -135.0)
            .to_radians()
            - std::f32::consts::FRAC_PI_2
    };
    let angle = to_angle(value);
    if fill && value > 0 {
        let start = to_angle(0);
        let steps = 16;
        let points: Vec<egui::Pos2> = (0..=steps)
            .map(|step| {
                let at = start + (angle - start) * (step as f32) / (steps as f32);
                center + Vec2::angled(at) * (radius - 1.0)
            })
            .collect();
        ui.painter().add(egui::Shape::line(
            points,
            Stroke::new(2.0, visuals.selection.bg_fill),
        ));
    }
    let tip = center + Vec2::angled(angle) * (radius - 2.0);
    ui.painter()
        .line_segment([center, tip], Stroke::new(1.5, visuals.selection.bg_fill));
    PanKnob {
        change: changed,
        boundary,
    }
}

/// "C" (center), "L40" or "R30".
fn pan_label(pan: u8) -> String {
    match i32::from(pan).saturating_sub(64) {
        0 => "C".to_owned(),
        offset if offset < 0 => format!("L{}", offset.unsigned_abs()),
        offset => format!("R{offset}"),
    }
}

#[cfg(test)]
mod tests {
    use gscore_model::MASTER_UNITY;

    use super::{
        TRACK_UNITY, db_rect, db_text, db_value, pan_rect, solo_rect, volume_from_db, volume_rect,
    };
    use egui::{Rect, Vec2, pos2};

    #[test]
    fn the_fader_starts_after_the_solo_button() {
        let row = Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(452.0, 24.0));
        let gap = volume_rect(row).left() - solo_rect(row).right();
        assert!(
            gap >= 1.0,
            "the fader starts {gap} points from the solo button: they collide"
        );
    }

    #[test]
    fn the_level_text_clears_the_volume_handle() {
        // The handle at 0 dB sits at the slider's right end; the text must not start under
        // it (it is wider than the visible handle's inset).
        let row = Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(452.0, 24.0));
        let gap = db_rect(row).left() - volume_rect(row).right();
        assert!(
            gap >= 6.0,
            "the level text starts {gap} points after the slider"
        );
        assert!(db_rect(row).right() <= pan_rect(row).left() + 8.0);
    }

    #[test]
    fn track_volumes_are_shown_as_the_synthesizer_plays_them() {
        assert_eq!(db_text(0, TRACK_UNITY), "−∞ dB");
        assert_eq!(db_text(127, TRACK_UNITY), "0.0 dB");
        // (64/127)² of the amplitude, shown in half-decibel steps.
        assert_eq!(db_text(64, TRACK_UNITY), "−12.0 dB");
        assert_eq!(db_text(32, TRACK_UNITY), "−24.0 dB");
        // Below -36 dB the readout is silence, as Guitar Pro's fader.
        assert_eq!(db_text(15, TRACK_UNITY), "−∞ dB");
        assert_eq!(db_text(16, TRACK_UNITY), "−36.0 dB");
    }

    #[test]
    fn a_typed_level_rounds_to_the_half_decibel_readout() {
        // -11 dB lies between steps; the nearest is shown, exactly -11.0.
        let volume = volume_from_db(-11.0, TRACK_UNITY);
        assert_eq!(volume, 67);
        assert_eq!(db_text(volume, TRACK_UNITY), "−11.0 dB");
        // Under the floor it is silence.
        assert_eq!(volume_from_db(-36.0, TRACK_UNITY), 16);
        assert_eq!(volume_from_db(-36.5, TRACK_UNITY), 0);
        assert_eq!(volume_from_db(-40.0, TRACK_UNITY), 0);
    }

    #[test]
    fn the_master_is_unity_at_its_default_and_has_headroom() {
        assert_eq!(db_text(MASTER_UNITY, MASTER_UNITY), "0.0 dB");
        assert_eq!(db_text(127, MASTER_UNITY), "+4.5 dB");
        assert!(db_text(48, MASTER_UNITY).starts_with('−'));
    }

    #[test]
    fn decibels_map_back_to_volumes() {
        assert_eq!(volume_from_db(0.0, TRACK_UNITY), 127);
        assert_eq!(volume_from_db(-12.0, TRACK_UNITY), 64);
        assert_eq!(volume_from_db(-24.0, TRACK_UNITY), 32);
        assert_eq!(volume_from_db(6.0, TRACK_UNITY), 127, "clamped");
        assert_eq!(volume_from_db(f32::NEG_INFINITY, TRACK_UNITY), 0);
        assert_eq!(volume_from_db(-200.0, TRACK_UNITY), 0);
        assert_eq!(volume_from_db(0.0, MASTER_UNITY), MASTER_UNITY);
        // Every volume above the silence floor maps to itself; the ones below it are
        // silence, so an edit there would make them truly silent.
        for volume in 16..=127_u8 {
            assert_eq!(
                volume_from_db(db_value(volume, TRACK_UNITY), TRACK_UNITY),
                volume
            );
        }
        for volume in 1..=15_u8 {
            assert_eq!(
                volume_from_db(db_value(volume, TRACK_UNITY), TRACK_UNITY),
                0
            );
        }
    }
}
