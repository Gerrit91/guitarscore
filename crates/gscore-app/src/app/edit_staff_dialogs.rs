//! The fields of the staff dialogs: one small form per tile. Choices show the engraved
//! sign next to what it does and are chosen with a click; the larger pickers (tempo,
//! time and key signature, section, endings) are in `staff_pickers`.

use egui::{RichText, vec2};
use gscore_model::{Feel, Fermata};

use super::direction_picker;
use super::edit_staff::{Dialog, StaffState, Target};
use super::icons;
use super::staff_pickers;
use super::staff_widgets::{choice, choice_with_sign, feel_detail, glyph_in, paint_feel, sign_in};

/// The window title of a dialog.
pub(super) fn title(dialog: Dialog) -> &'static str {
    match dialog {
        Dialog::Tempo => "Tempo",
        Dialog::Time => "Time signature",
        Dialog::Key => "Key signature",
        Dialog::Clef => "Clef",
        Dialog::Section => "Section",
        Dialog::RepeatStart => "Start repeat",
        Dialog::RepeatEnd => "End repeat",
        Dialog::Endings => "Alternative endings",
        Dialog::Feel => "Swing feel",
        Dialog::Fermata => "Fermata",
        Dialog::Directions => "Jumps and codas",
    }
}

/// The width of a dialog's content.
pub(super) fn width(dialog: Dialog) -> f32 {
    match dialog {
        Dialog::Key => 340.0,
        Dialog::Clef => 330.0,
        Dialog::Feel => 430.0,
        Dialog::Section => 380.0,
        Dialog::Directions => 470.0,
        Dialog::Tempo | Dialog::Fermata => 380.0,
        _ => 330.0,
    }
}

/// A small, weak hint line.
pub(super) fn hint(ui: &mut egui::Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(text).small().weak());
}

/// Paints music-font glyphs into a choice row's sign box.
fn glyphs(text: &'static str, size: f32) -> impl FnOnce(&egui::Painter, egui::Rect, egui::Color32) {
    move |painter, rect, ink| sign_in(painter, rect, text, size, ink)
}

/// Paints a clef on a small staff into a choice row's sign box, on `line` from the lowest.
fn on_staff(
    clef: &'static str,
    line: u8,
) -> impl FnOnce(&egui::Painter, egui::Rect, egui::Color32) {
    /// The distance of the lines: a treble clef is seven of them high.
    const SPACE: f32 = 5.0;
    move |painter, rect, ink| {
        let y = |line: u8| (2.0 - f32::from(line)) * SPACE;
        let lines = rect.x_range().shrink(14.0);
        for own in 0..5 {
            let stroke = egui::Stroke::new(1.0, ink.gamma_multiply(0.35));
            painter.hline(lines, rect.center().y + y(own), stroke);
        }
        glyph_in(painter, rect, clef, 4.0 * SPACE, y(line), ink);
    }
}

/// The dialog's fields.
pub(super) fn body(ui: &mut egui::Ui, state: &mut StaffState, target: Target) {
    state.error = None;
    ui.spacing_mut().item_spacing.y = 4.0;
    match target.dialog {
        Dialog::Tempo => staff_pickers::tempo(ui, state),
        Dialog::Time => staff_pickers::time(ui, state),
        Dialog::Key => staff_pickers::key(ui, state),
        Dialog::Clef => {
            // Each sign with the staff line it stands on, from the lowest.
            for (clef, sign, line) in [
                (gscore_model::Clef::Treble, "\u{E050}", 1),
                (gscore_model::Clef::Bass, "\u{E062}", 3),
                (gscore_model::Clef::Alto, "\u{E05C}", 2),
                (gscore_model::Clef::Tenor, "\u{E05C}", 3),
            ] {
                if choice(
                    ui,
                    state.clef == clef,
                    clef.label(),
                    clef_detail(clef),
                    on_staff(sign, line),
                )
                .clicked()
                {
                    state.clef = clef;
                }
            }
            let holds = match target.last {
                Some(last) => format!(
                    "Changes the selected bars {} to {} of this track.",
                    target.measure.get().saturating_add(1),
                    last.get().saturating_add(1)
                ),
                None => "The clef holds from this bar until the next clef change.".to_owned(),
            };
            hint(ui, &holds);
        }
        Dialog::Section => staff_pickers::section(ui, state),
        Dialog::Directions => direction_picker::show(ui, state),
        Dialog::RepeatStart => {
            for (on, name, detail, sign) in [
                (false, "No repeat start", "A plain barline.", "\u{E030}"),
                (
                    true,
                    "Start repeat at this bar",
                    "Playing returns here from the next end repeat.",
                    "\u{E040}",
                ),
            ] {
                if choice(
                    ui,
                    state.repeat_start == on,
                    name,
                    detail,
                    glyphs(sign, 30.0),
                )
                .clicked()
                {
                    state.repeat_start = on;
                }
            }
        }
        Dialog::RepeatEnd => {
            for (on, name, detail, sign) in [
                (false, "No repeat end", "A plain barline.", "\u{E030}"),
                (
                    true,
                    "End the repeat at this bar",
                    "Playing jumps back to the start repeat.",
                    "\u{E041}",
                ),
            ] {
                if choice(ui, state.repeat_end == on, name, detail, glyphs(sign, 30.0)).clicked() {
                    state.repeat_end = on;
                }
            }
            ui.add_space(4.0);
            ui.add_enabled_ui(state.repeat_end, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Played again");
                    let response = ui.add(
                        egui::DragValue::new(&mut state.repeat_count)
                            .range(1..=127)
                            .suffix(" ×"),
                    );
                    ui.ctx().accesskit_node_builder(response.id, |node| {
                        node.set_label("Repeat count");
                    });
                    // A small split pair: one time fewer over one time more.
                    let (down, up) = icons::step_pair(
                        ui,
                        ("One time fewer", "One time fewer", state.repeat_count > 1),
                        ("One time more", "One time more", state.repeat_count < 127),
                    );
                    if down {
                        state.repeat_count = state.repeat_count.saturating_sub(1).max(1);
                    }
                    if up {
                        state.repeat_count = state.repeat_count.saturating_add(1).min(127);
                    }
                });
            });
        }
        Dialog::Endings => staff_pickers::endings(ui, state),
        Dialog::Feel => {
            for feel in Feel::ALL {
                let paint = move |painter: &egui::Painter, rect: egui::Rect, ink| {
                    paint_feel(painter, rect.shrink2(vec2(6.0, 0.0)), feel, 20.0, ink);
                };
                if choice_with_sign(
                    ui,
                    state.feel == feel,
                    feel.label(),
                    feel_detail(feel),
                    120.0,
                    paint,
                )
                .clicked()
                {
                    state.feel = feel;
                }
            }
            hint(
                ui,
                "Holds for the following bars, up to the next bar with its own feel. GP3-5 \
                 files keep only the triplet feels.",
            );
        }
        Dialog::Fermata => {
            for fermata in Fermata::ALL {
                let (sign, detail) = fermata_sign(fermata);
                if choice(
                    ui,
                    state.fermata == Some(fermata),
                    fermata.label(),
                    detail,
                    glyphs(sign, 36.0),
                )
                .clicked()
                {
                    state.fermata = Some(fermata);
                }
            }
            hint(
                ui,
                "It stands over the cursor's beat, and playback holds there.",
            );
        }
    }
}

/// What a clef is for.
fn clef_detail(clef: gscore_model::Clef) -> &'static str {
    match clef {
        gscore_model::Clef::Treble => "Guitars and other high instruments.",
        gscore_model::Clef::Bass => "Basses and low instruments.",
        gscore_model::Clef::Alto => "C clef on the middle line.",
        gscore_model::Clef::Tenor => "C clef on the fourth line from the bottom.",
    }
}

/// A fermata's glyph and what it does.
fn fermata_sign(fermata: Fermata) -> (&'static str, &'static str) {
    match fermata {
        Fermata::VeryShort => ("\u{E4C2}", "A brief hold."),
        Fermata::Short => ("\u{E4C4}", "A short hold."),
        Fermata::Medium => ("\u{E4C0}", "The usual fermata: hold about twice as long."),
        Fermata::Long => ("\u{E4C6}", "A long hold."),
        Fermata::VeryLong => ("\u{E4C8}", "A very long hold."),
    }
}
