//! Per-string tuning corrections stored locally, independent of the score and input device.

use super::{GuitarScoreApp, note_name};

fn key(strings: &[(u8, u8)]) -> String {
    strings
        .iter()
        .map(|(_, p)| p.to_string())
        .collect::<Vec<_>>()
        .join("-")
}

pub(super) fn values<'a>(app: &'a GuitarScoreApp, strings: &[(u8, u8)]) -> &'a [f32] {
    app.settings
        .tuner_offsets
        .get(&key(strings))
        .filter(|v| v.len() == strings.len())
        .map_or(&[], Vec::as_slice)
}

pub(super) fn label(number: u8, pitch: u8, cents: f32) -> String {
    let name = format!("{number}: {}", note_name(pitch));
    if cents == 0.0 {
        name
    } else {
        format!("{name} {cents:+.1}¢")
    }
}

fn reference_key(strings: &[(u8, u8)], note: u8) -> String {
    format!("{}/{note}", key(strings))
}

pub(super) fn reference(app: &GuitarScoreApp, strings: &[(u8, u8)], note: u8) -> f32 {
    app.settings
        .tuner_references
        .get(&reference_key(strings, note))
        .copied()
        .unwrap_or_default()
}

fn save_strings(app: &mut GuitarScoreApp, strings: &[(u8, u8)], offsets: Vec<f32>) {
    if offsets.iter().all(|&v| v == 0.0) {
        app.settings.tuner_offsets.remove(&key(strings));
    } else {
        app.settings.tuner_offsets.insert(key(strings), offsets);
    }
    app.save_settings();
}

pub(super) fn reference_editor(
    ui: &mut egui::Ui,
    app: &mut GuitarScoreApp,
    strings: &[(u8, u8)],
    note: u8,
    active: Option<usize>,
) {
    let (label, mut cents) = match active.and_then(|i| strings.get(i).map(|s| (i, s.0))) {
        Some((i, number)) => (
            format!("String {number} offset"),
            values(app, strings).get(i).copied().unwrap_or_default(),
        ),
        None => (
            format!("{} offset", note_name(note)),
            reference(app, strings, note),
        ),
    };
    ui.horizontal(|ui| {
        ui.label(label);
        let response = ui.add(
            egui::DragValue::new(&mut cents)
                .speed(0.1)
                .range(-50.0..=50.0)
                .fixed_decimals(1)
                .suffix(" cents"),
        );
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_label("Reference offset in cents");
        });
        let reset = ui
            .add_enabled(cents != 0.0, egui::Button::new("Reset"))
            .clicked();
        if response.changed() || reset {
            if let Some(i) = active {
                let mut offsets = values(app, strings).to_vec();
                offsets.resize(strings.len(), 0.0);
                if let Some(value) = offsets.get_mut(i) {
                    *value = if reset { 0.0 } else { cents };
                    save_strings(app, strings, offsets);
                }
                return;
            }
            let key = reference_key(strings, note);
            if reset || cents == 0.0 {
                app.settings.tuner_references.remove(&key);
            } else {
                app.settings.tuner_references.insert(key, cents);
            }
            app.save_settings();
        }
    });
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn editor(ui: &mut egui::Ui, app: &mut GuitarScoreApp, strings: &[(u8, u8)]) {
    if !(1..=8).contains(&strings.len()) {
        return;
    }
    ui.collapsing("String offsets", |ui| {
        ui.label("Cents per string. Saved locally for this tuning.");
        let mut offsets = values(app, strings).to_vec();
        offsets.resize(strings.len(), 0.0);
        let mut changed = false;
        egui::Grid::new("string_offsets")
            .num_columns(6)
            .show(ui, |ui| {
                for (i, (&(number, pitch), cents)) in strings.iter().zip(&mut offsets).enumerate() {
                    if i > 0 && i % 3 == 0 {
                        ui.end_row();
                    }
                    ui.label(format!("{number} · {}", note_name(pitch)));
                    let response = ui.add(
                        egui::DragValue::new(cents)
                            .speed(0.1)
                            .range(-50.0..=50.0)
                            .fixed_decimals(1),
                    );
                    ui.ctx().accesskit_node_builder(response.id, |node| {
                        node.set_label(format!("String {number} offset in cents"));
                    });
                    changed |= response.changed();
                }
            });
        if ui.small_button("Reset offsets").clicked() {
            offsets.fill(0.0);
            changed = true;
        }
        if changed {
            save_strings(app, strings, offsets);
        }
    });
}
