//! The 4-band EQ block's editor: its frequency response with a handle per band and cut,
//! and its knobs in columns from the low cut through the bands to the high cut.

use super::spectrum::Spectrum;
use super::spectrum_plot::{self as plot, frequency_at, share_frequency, x_of};
use egui::{Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, pos2, vec2};
use gscore_guitar::{BandShape, knob_ranges};

use crate::app::string_sound::{CELL, round_knob};
use crate::app::style;
use crate::chain_settings::{BandShapeSetting, BlockSetting};
use gscore_sound_state::labels as knobs;

const EQ_DB: f32 = 18.0;
/// The curve's height and how many points draw it.
const EQ_CURVE_HEIGHT: f32 = 172.0;
const EQ_CURVE_STEPS: usize = 240;
/// The radius of a handle's dot and the reach of the mouse around it.
const EQ_HANDLE: f32 = 7.5;
const EQ_HANDLE_HIT: f32 = 9.0;
/// The rate the curve is drawn at (the filters are the same at 44.1 and 48 kHz; this is
/// the range GuitarScore's output uses).
const EQ_RATE: f32 = 48_000.0;

/// The grey of the cuts' handles and curves.
const CUT_COLOR: Color32 = Color32::from_rgb(0x92, 0x9A, 0xA8);
/// The bands' colors, low to high: band 1 blue, 2 green, 3 amber, 4 pink.
const BAND_COLORS: [Color32; gscore_guitar::BANDS] = [
    Color32::from_rgb(0x5F, 0xA8, 0xFF),
    Color32::from_rgb(0x54, 0xC9, 0x8A),
    Color32::from_rgb(0xE9, 0xA8, 0x2E),
    Color32::from_rgb(0xD8, 0x73, 0xC0),
];

/// Band `band`'s color (the cuts' grey for a band out of range).
fn band_color(band: usize) -> Color32 {
    BAND_COLORS.get(band).copied().unwrap_or(CUT_COLOR)
}

/// Where `gain_db` sits up or down the curve.
fn y_of(gain_db: f32, rect: Rect) -> f32 {
    rect.center().y - (gain_db / EQ_DB).clamp(-1.0, 1.0) * rect.height() / 2.0
}

/// The gain under `y` on the curve.
fn gain_at_y(y: f32, rect: Rect) -> f32 {
    if rect.height() <= 0.0 {
        return 0.0;
    }
    ((rect.center().y - y) / (rect.height() / 2.0) * EQ_DB).clamp(-EQ_DB, EQ_DB)
}

/// A frequency as the handles show it.
fn hz_text(hz: f32) -> String {
    if hz >= 1_000.0 {
        format!("{:.2} kHz", hz / 1_000.0)
    } else {
        format!("{hz:.0} Hz")
    }
}

/// A gain as the handles show it.
fn db_text(gain_db: f32) -> String {
    format!("{gain_db:+.1} dB")
}

/// Band `band`'s shape as the block has it (the settings file may hold a shape the band
/// cannot take; the engine fits it the same way).
fn block_shape(block: &BlockSetting, band: usize) -> BandShape {
    block
        .eq_band_shape
        .get(band)
        .copied()
        .map_or_else(|| BandShape::of(band), BandShapeSetting::shape)
}

/// The two shapes an outer band can be: its own shelf (low on band 1, high on band 4) and
/// a bell.
fn outer_shapes(band: usize) -> [BandShapeSetting; 2] {
    if band == 0 {
        [BandShapeSetting::LowShelf, BandShapeSetting::Bell]
    } else {
        [BandShapeSetting::HighShelf, BandShapeSetting::Bell]
    }
}

/// The EQ's values, as the engine takes them.
fn eq_values(block: &BlockSetting) -> gscore_guitar::EqKnobs {
    gscore_guitar::EqKnobs {
        low_cut: block.low_cut,
        high_cut: block.high_cut,
        band_freq: block.eq_band_freq,
        band_gain: block.eq_band_gain,
        band_q: block.eq_band_q,
        band_shape: std::array::from_fn(|band| block_shape(block, band)),
    }
}

/// One band's handle on the curve: drag it for frequency and gain, Shift+drag or the
/// wheel for its width (a bell's Q), double-click for the defaults.
#[allow(clippy::too_many_arguments)]
fn band_handle(
    ui: &mut egui::Ui,
    rect: Rect,
    band: usize,
    shape: BandShape,
    freq: &mut f32,
    gain: &mut f32,
    q: &mut f32,
    reset: (f32, f32),
) -> bool {
    let (reset_freq, reset_q) = reset;
    let number = band.saturating_add(1);
    let at = pos2(x_of(*freq, rect), y_of(*gain, rect));
    let response = ui.interact(
        Rect::from_center_size(at, vec2(2.0 * EQ_HANDLE_HIT, 2.0 * EQ_HANDLE_HIT)),
        ui.scope_id().with(("eq_band_handle", band)),
        Sense::click_and_drag(),
    );
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(format!("Band {number} handle"));
        node.set_role(egui::Role::Slider);
    });
    let tip = if shape == BandShape::Bell {
        format!(
            "Band {number} ({})\n{} · {} · Q {:.2}\nDrag: frequency and gain. Shift+drag or \
             the wheel: width. Double-click: reset.",
            shape.label(),
            hz_text(*freq),
            db_text(*gain),
            *q
        )
    } else {
        format!(
            "Band {number} ({})\n{} · {}\nDrag: frequency and gain. Double-click: reset.",
            shape.label(),
            hz_text(*freq),
            db_text(*gain)
        )
    };
    let response = response.on_hover_text(tip);
    let mut changed = false;
    if response.double_clicked() {
        if (*freq - reset_freq).abs() > f32::EPSILON {
            *freq = reset_freq;
            changed = true;
        }
        if (*gain).abs() > f32::EPSILON {
            *gain = 0.0;
            changed = true;
        }
        if shape == BandShape::Bell && (*q - reset_q).abs() > f32::EPSILON {
            *q = reset_q;
            changed = true;
        }
    } else if response.dragged() {
        let shift = ui.input(|input| input.modifiers.shift);
        if shape == BandShape::Bell && shift {
            let delta = ui.input(|input| input.pointer.delta().x);
            let new =
                (*q * (delta / 80.0).exp()).clamp(knob_ranges::BAND_Q.0, knob_ranges::BAND_Q.1);
            if (new - *q).abs() > f32::EPSILON {
                *q = new;
                changed = true;
            }
        } else if let Some(pos) = response.interact_pointer_pos() {
            let new_freq = frequency_at(pos.x, rect);
            let new_gain = gain_at_y(pos.y, rect);
            if (new_freq - *freq).abs() > f32::EPSILON {
                *freq = new_freq;
                changed = true;
            }
            if (new_gain - *gain).abs() > f32::EPSILON {
                *gain = new_gain;
                changed = true;
            }
        }
    }
    if response.hovered() && shape == BandShape::Bell {
        // Only what the fingers do: a view may coast on after them, a value not.
        let scroll = ui.input(|input| {
            if input.scroll_source() == Some(egui::MouseWheelSource::Momentum) {
                0.0
            } else {
                input.smooth_scroll_delta.y
            }
        });
        if scroll.abs() > f32::EPSILON {
            let new =
                (*q * (scroll / 200.0).exp()).clamp(knob_ranges::BAND_Q.0, knob_ranges::BAND_Q.1);
            if (new - *q).abs() > f32::EPSILON {
                *q = new;
                changed = true;
            }
        }
    }
    changed
}

/// A cut's handle: drag it left or right for its frequency, double-click for the default.
fn cut_handle(ui: &mut egui::Ui, rect: Rect, value: &mut f32, reset: f32, label: &str) -> bool {
    let at = pos2(x_of(*value, rect), y_of(0.0, rect));
    let response = ui.interact(
        Rect::from_center_size(at, vec2(2.0 * EQ_HANDLE_HIT, 2.0 * EQ_HANDLE_HIT)),
        ui.scope_id().with(("eq_cut_handle", label)),
        Sense::click_and_drag(),
    );
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(format!("{label} handle"));
        node.set_role(egui::Role::Slider);
    });
    let response = response.on_hover_text(format!(
        "{label}\n{}\nDrag: frequency. Double-click: reset.",
        hz_text(*value)
    ));
    let mut changed = false;
    if response.double_clicked() {
        if (*value - reset).abs() > f32::EPSILON {
            *value = reset;
            changed = true;
        }
    } else if response.dragged()
        && let Some(pos) = response.interact_pointer_pos()
    {
        let limits = if label == knobs::LOW_CUT {
            knob_ranges::LOW_CUT
        } else {
            knob_ranges::HIGH_CUT
        };
        let new = frequency_at(pos.x, rect).clamp(limits.0, limits.1);
        if (new - *value).abs() > f32::EPSILON {
            *value = new;
            changed = true;
        }
    }
    changed
}

/// The EQ's frequency response above its knobs: the sum of every band and both cuts, each
/// band's own curve faint behind it, the 0 dB line, and a handle per band and cut. When the
/// live spectrum is there it is drawn first, so it shows what the curve acts on. Returns
/// whether a knob moved.
fn eq_curve(ui: &mut egui::Ui, block: &mut BlockSetting, spectrum: Option<&Spectrum>) -> bool {
    let tokens = style::tokens(ui);
    let width = ui.available_width().max(CELL.x);
    let (rect, response) = ui.allocate_exact_size(vec2(width, EQ_CURVE_HEIGHT), Sense::hover());
    if spectrum.is_some() {
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_label("Live spectrum");
            node.set_role(egui::Role::Image);
        });
        let _ = response.on_hover_text(
            "The sound reaching this EQ, from full scale to -100 dBFS on its own scale \
             behind the ±18 dB curve: the blocks before it shape it. Play the song to see \
             it move.",
        );
    }
    let painter = ui.painter_at(rect);
    let rect = plot::grid(&painter, rect, true);
    let defaults = gscore_guitar::EqKnobs::default();
    let mut changed = false;
    // The handles sit where the knobs have them now; drawing follows, so a drag shows its
    // result in the same frame.
    changed |= cut_handle(
        ui,
        rect,
        &mut block.low_cut,
        defaults.low_cut,
        knobs::LOW_CUT,
    );
    for band in 0..gscore_guitar::BANDS {
        let shape = block_shape(block, band);
        let (Some(freq), Some(gain), Some(q)) = (
            block.eq_band_freq.get_mut(band),
            block.eq_band_gain.get_mut(band),
            block.eq_band_q.get_mut(band),
        ) else {
            continue;
        };
        let reset = (
            defaults.band_freq.get(band).copied().unwrap_or(1_000.0),
            defaults.band_q.get(band).copied().unwrap_or(1.0),
        );
        changed |= band_handle(ui, rect, band, shape, freq, gain, q, reset);
    }
    changed |= cut_handle(
        ui,
        rect,
        &mut block.high_cut,
        defaults.high_cut,
        knobs::HIGH_CUT,
    );

    let response = gscore_guitar::EqResponse::new(EQ_RATE, eq_values(block));
    let zero = y_of(0.0, rect);
    for (db, label) in [
        (18.0, "+18"),
        (12.0, "+12"),
        (6.0, "+6"),
        (0.0, "0"),
        (-6.0, "−6"),
        (-12.0, "−12"),
        (-18.0, "−18"),
    ] {
        plot::tick(&painter, rect, y_of(db, rect), label);
    }
    if let Some(bands) = spectrum {
        plot::trace(&painter, rect, bands, 0.44);
    }
    // Each band's own curve faint behind the sum, then both cuts, then the sum itself.
    let draw = |gain_db: &dyn Fn(f32) -> f32, color: Color32, thickness: f32, shade: bool| {
        let points: Vec<Pos2> = (0..=EQ_CURVE_STEPS)
            .map(|step| {
                let share = step as f32 / EQ_CURVE_STEPS as f32;
                let hz = share_frequency(share);
                pos2(rect.left() + share * rect.width(), y_of(gain_db(hz), rect))
            })
            .collect();
        if shade {
            plot::fill(&painter, &points, zero, color.gamma_multiply(0.32), false);
        }
        painter.add(egui::Shape::line(points, Stroke::new(thickness, color)));
    };
    for band in 0..gscore_guitar::BANDS {
        draw(
            &|hz| response.band_db(band, hz),
            band_color(band).gamma_multiply(0.85),
            1.0,
            true,
        );
    }
    draw(
        &|hz| response.low_cut_db(hz),
        CUT_COLOR.gamma_multiply(0.45),
        1.0,
        true,
    );
    draw(
        &|hz| response.high_cut_db(hz),
        CUT_COLOR.gamma_multiply(0.45),
        1.0,
        true,
    );
    draw(
        &|hz| response.total_db(hz),
        tokens.text.gamma_multiply(0.88),
        1.8,
        false,
    );
    // The handles last, where the knobs now put them.
    for band in 0..gscore_guitar::BANDS {
        let (Some(freq), Some(gain)) = (
            block.eq_band_freq.get(band).copied(),
            block.eq_band_gain.get(band).copied(),
        ) else {
            continue;
        };
        let at = pos2(x_of(freq, rect), y_of(gain, rect));
        let color = band_color(band);
        painter.circle_filled(at, EQ_HANDLE + 4.0, color.gamma_multiply(0.2));
        painter.circle_filled(at, EQ_HANDLE, color);
        painter.circle_stroke(at, EQ_HANDLE, Stroke::new(1.5, plot::INK));
        painter.text(
            at,
            Align2::CENTER_CENTER,
            (band + 1).to_string(),
            FontId::proportional(10.0),
            plot::INK,
        );
    }
    for value in [block.low_cut, block.high_cut] {
        let at = pos2(x_of(value, rect), zero);
        painter.circle_filled(at, EQ_HANDLE - 1.0, CUT_COLOR);
        painter.circle_stroke(at, EQ_HANDLE - 1.0, Stroke::new(1.5, tokens.panel));
    }
    changed
}

/// The full window snapshots are silent. Exercise the live layers without an audio device.
#[test]
fn live_spectrum_and_eq_overlay() {
    let _gpu = crate::test_support::lock_gpu();
    let mut block = BlockSetting::of(crate::chain_settings::BlockChoice::Eq);
    block.eq_band_gain = [2.0, 7.0, -5.0, 3.0];
    let bands = std::array::from_fn(|i| {
        let x = i as f32;
        -26.0 - (x - 20.0).abs() * 1.1 + (x * 0.6).sin() * 9.0 + (x * 1.85).cos() * 6.0
    });
    let mut spectrum = Spectrum::default();
    let source = Some((0, None, 1));
    spectrum.update(source, bands.map(|db| db * 0.8 + 4.0), 0.0);
    spectrum.update(source, bands, 0.5);
    let mut harness = egui_kittest::Harness::builder()
        .with_size(vec2(716.0, 392.0))
        .wgpu()
        .build_ui(|ui| {
            style::install(ui.ctx());
            eq_curve(ui, &mut block, Some(&spectrum));
            super::amp_knobs::spectrum_graph(ui, &spectrum, true);
        });
    harness.run();
    harness.hover_at(pos2(300.0, 280.0));
    harness.run();
    // Match the tolerance of the full EQ window for anti-aliasing across GPUs.
    harness.snapshot_options(
        "live_spectrum_and_eq",
        &egui_kittest::SnapshotOptions::new().threshold(2.0),
    );
}

/// One titled column of the EQ's knobs, tinted in its band's color.
fn eq_column<R>(
    ui: &mut egui::Ui,
    title: &str,
    color: Color32,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    ui.vertical(|ui| {
        ui.set_width(CELL.x);
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new(title)
                    .font(FontId::proportional(9.0))
                    .strong()
                    .color(color),
            );
        });
        add(ui)
    })
    .inner
}

/// The 4-band EQ: its frequency response with a handle per band and cut, then the knobs in
/// columns from the low cut through the bands to the high cut. Band 1 is a low shelf and
/// band 4 a high shelf; the middle two are bells. `spectrum` is the live signal reaching the
/// block, drawn behind the curve when the window has it.
pub(super) fn eq_knobs(
    ui: &mut egui::Ui,
    block: &mut BlockSetting,
    spectrum: Option<&Spectrum>,
) -> bool {
    let mut changed = eq_curve(ui, block, spectrum);
    ui.add_space(4.0);
    let defaults = gscore_guitar::EqKnobs::default();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        changed |= eq_column(ui, knobs::LOW_CUT, CUT_COLOR, |ui| {
            round_knob(
                ui,
                &mut block.low_cut,
                knob_ranges::LOW_CUT,
                knobs::LOW_CUT,
                " Hz",
                30.0,
                true,
                "Takes away everything below this frequency: rumble, a kick's mud, a boom.",
            )
            .changed
        });
        for band in 0..gscore_guitar::BANDS {
            let shape = block_shape(block, band);
            let number = band.saturating_add(1);
            let color = band_color(band);
            let default_freq = defaults.band_freq.get(band).copied().unwrap_or(1_000.0);
            let default_q = defaults.band_q.get(band).copied().unwrap_or(1.0);
            changed |= eq_column(ui, &format!("Band {number}"), color, |ui| {
                let (Some(freq), Some(gain), Some(q)) = (
                    block.eq_band_freq.get_mut(band),
                    block.eq_band_gain.get_mut(band),
                    block.eq_band_q.get_mut(band),
                ) else {
                    return false;
                };
                let mut moved = false;
                moved |= round_knob(
                    ui,
                    freq,
                    knob_ranges::BAND_FREQ,
                    knobs::eq_freq_label(band),
                    " Hz",
                    default_freq,
                    true,
                    &format!("Band {number} ({}): where it acts.", shape.label()),
                )
                .changed;
                moved |= round_knob(
                    ui,
                    gain,
                    knob_ranges::EQ_GAIN,
                    knobs::eq_gain_label(band),
                    " dB",
                    0.0,
                    false,
                    &format!(
                        "Band {number} ({}): up to make this range stand out, down to take \
                         it away.",
                        shape.label()
                    ),
                )
                .changed;
                if band == 0 || band.saturating_add(1) == gscore_guitar::BANDS {
                    // An outer band is a shelf or a bell; the row is its Shape knob.
                    let choices = outer_shapes(band);
                    let label = |choice: BandShapeSetting| {
                        if choice == BandShapeSetting::Bell {
                            "Bell"
                        } else {
                            "Shelf"
                        }
                    };
                    let tips: Vec<String> = choices
                        .iter()
                        .map(|choice| {
                            format!("Band {number}: make it a {}", choice.label().to_lowercase())
                        })
                        .collect();
                    let items: Vec<(&str, &str, &str, bool)> = choices
                        .iter()
                        .zip(&tips)
                        .map(|(choice, tip)| (label(*choice), label(*choice), tip.as_str(), true))
                        .collect();
                    let chosen = choices
                        .iter()
                        .position(|choice| choice.shape() == shape)
                        .unwrap_or(0);
                    if let Some(index) =
                        super::tiles::segments_compact_with_tips(ui, &items, chosen)
                        && let Some(choice) = choices.get(index)
                    {
                        if let Some(slot) = block.eq_band_shape.get_mut(band) {
                            *slot = *choice;
                        }
                        moved = true;
                    }
                }
                if shape == BandShape::Bell {
                    moved |= round_knob(
                        ui,
                        q,
                        knob_ranges::BAND_Q,
                        knobs::eq_q_label(band),
                        "",
                        default_q,
                        false,
                        &format!(
                            "Band {number}'s width: high for a narrow notch, low for a wide \
                             lift."
                        ),
                    )
                    .changed;
                }
                moved
            });
        }
        changed |= eq_column(ui, knobs::HIGH_CUT, CUT_COLOR, |ui| {
            round_knob(
                ui,
                &mut block.high_cut,
                knob_ranges::HIGH_CUT,
                knobs::HIGH_CUT,
                " Hz",
                18_000.0,
                true,
                "Takes away everything above this frequency: fizz, hiss, a cymbal's harshness.",
            )
            .changed
        });
    });
    changed
}
