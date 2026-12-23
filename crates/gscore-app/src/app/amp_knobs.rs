//! The knobs of an amp block in the Sound chain window (its kind, guitar amps above bass
//! amps, and the channel of an amp with several, chosen by clicking their names, then Gain,
//! the tone stack and the output level as round knobs), of a drive pedal (its kind, grouped
//! the same way, then its knobs), and of a compressor (its type, then that type's switches and knobs, and
//! its gain-reduction meter). The EQ's own editor is in [`super::eq_editor`].

use egui::{Align2, FontId, Rect, RichText, Sense, Stroke, pos2, vec2};
use gscore_audio::{SPECTRUM_BANDS, SPECTRUM_FLOOR_DB, SPECTRUM_TOP_DB};
use gscore_guitar::{AmpKind, DriveKind, knob_ranges};

use crate::app::string_sound::round_knob;
use crate::app::style;
use crate::chain_settings::{
    AmpVoiceSetting, BlockSetting, BusAttackSetting, BusRatioSetting, BusReleaseSetting,
    CompModelSetting, CompRatioSetting, DriveKindSetting,
};
use gscore_sound_state::labels as knobs;

/// What each amp kind is, for its tooltip.
fn amp_tip(kind: AmpKind) -> &'static str {
    match kind {
        AmpKind::ModernHighGain => {
            "A modern three-channel high-gain head: Clean, a pushed Crunch, and a tight, \
             saturated Lead for heavy rhythm and solos."
        }
        AmpKind::BritishClassic => {
            "A classic British head with one channel: open and mid-forward, from the edge of \
             breakup to a rock lead as the gain goes up."
        }
        AmpKind::AmericanClean => {
            "An American clean combo with one channel: bright and scooped, clean far up; it \
             breaks up only when turned up and picked hard."
        }
        AmpKind::SolidStateBass => {
            "A solid-state bass head: the whole low end, clean at low gain, a growl when \
             turned up."
        }
        AmpKind::TubeBass => {
            "A tube bass head: warmer and rounder, softer treble; it breaks up earlier into a \
             thick growl."
        }
    }
}

/// What each channel of the high-gain head is, for its tooltip.
fn channel_tip(voice: AmpVoiceSetting) -> &'static str {
    match voice {
        AmpVoiceSetting::Clean => "One stage, little gain: clean until picked hard.",
        AmpVoiceSetting::Crunch => "Two stages: a pushed, crunchy rhythm.",
        AmpVoiceSetting::Lead => {
            "Three stages, pushed mids and a tight low end: high-gain lead and rhythm."
        }
        other => amp_tip(other.kind()),
    }
}

/// The kinds of one group (guitar or bass) as a segment column under a small heading; the
/// kind clicked, if any. `chosen` is highlighted when it is in the group.
fn kind_column<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    heading: &str,
    kinds: &[T],
    chosen: T,
    describe: impl Fn(T) -> (&'static str, &'static str),
) -> Option<T> {
    ui.label(RichText::new(heading).small().weak());
    let items: Vec<(&str, &str, &str, bool)> = kinds
        .iter()
        .map(|kind| {
            let (label, tip) = describe(*kind);
            (label, label, tip, true)
        })
        .collect();
    let at = kinds
        .iter()
        .position(|kind| *kind == chosen)
        .unwrap_or(usize::MAX);
    super::tiles::segments_with_tips_vertical(ui, &items, at)
        .and_then(|index| kinds.get(index).copied())
}

/// The amp kinds, guitar amps above bass amps, and the chosen amp's channels when it has
/// several; whether the voice changed.
fn amp_choice(ui: &mut egui::Ui, block: &mut BlockSetting) -> bool {
    let kind = block.voice.kind();
    let mut picked = None;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        let describe = |kind: AmpKind| (kind.label(), amp_tip(kind));
        picked = kind_column(ui, "Guitar amps", &AmpKind::GUITAR, kind, describe);
        ui.add_space(4.0);
        picked = kind_column(ui, "Bass amps", &AmpKind::BASS, kind, describe).or(picked);
    });
    let mut changed = false;
    if let Some(new) = picked
        && new != kind
        && let Some(first) = new.channels().first()
    {
        block.voice = AmpVoiceSetting::of(*first);
        changed = true;
    }
    let channels = block.voice.kind().channels();
    if channels.len() > 1 {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new("Channel").small().weak());
            let items: Vec<(&str, &str, &str, bool)> = channels
                .iter()
                .map(|voice| {
                    let setting = AmpVoiceSetting::of(*voice);
                    (voice.label(), voice.label(), channel_tip(setting), true)
                })
                .collect();
            let at = channels
                .iter()
                .position(|voice| *voice == block.voice.voice())
                .unwrap_or(0);
            if let Some(index) = super::tiles::segments_with_tips_vertical(ui, &items, at)
                && let Some(voice) = channels.get(index)
            {
                let voice = AmpVoiceSetting::of(*voice);
                changed |= voice != block.voice;
                block.voice = voice;
            }
        });
    }
    changed
}

/// The amp's kind, channel and knobs; whether anything changed.
pub(super) fn amp_knobs(ui: &mut egui::Ui, block: &mut BlockSetting) -> bool {
    let mut changed = amp_choice(ui, block);
    ui.add_space(4.0);
    let knobs: [(&mut f32, &str, &str); 4] = [
        (
            &mut block.drive,
            knobs::GAIN,
            "How hard the preamp is driven: how much it distorts, and how long notes sustain.",
        ),
        (
            &mut block.bass,
            knobs::BASS,
            "The lows after the preamp, ±12 dB (0.5 flat).",
        ),
        (
            &mut block.middle,
            knobs::MID,
            "The mids around 700 Hz, ±12 dB (0.5 flat): down scoops, up cuts through.",
        ),
        (
            &mut block.treble,
            knobs::TREBLE,
            "The highs above 3 kHz, ±12 dB (0.5 flat).",
        ),
    ];
    for (value, label, tip) in knobs {
        changed |= round_knob(ui, value, knob_ranges::AMP, label, "", 0.5, false, tip).changed;
    }
    changed |= round_knob(
        ui,
        &mut block.gain_db,
        knob_ranges::LEVEL,
        knobs::LEVEL,
        " dB",
        0.0,
        false,
        "The amp's output level.",
    )
    .changed;
    changed
}

/// What each drive pedal is, for its tooltip.
fn drive_tip(kind: DriveKindSetting) -> &'static str {
    match kind {
        DriveKindSetting::Overdrive => {
            "A mid-hump overdrive: warm and mild on its own, the clean lows beside it; in front \
             of a high-gain amp, Drive low and Level up tightens it."
        }
        DriveKindSetting::Distortion => {
            "A hard-clipping distortion: thick and compressed, nothing clean past it. Tone is a \
             lowpass after the clipping."
        }
        DriveKindSetting::BassDrive => {
            "A modern bass drive: the bass's low end stays clean, blended with a bright, hard \
             growl of what lies above Tight (the low mids and the strings' clank)."
        }
    }
}

/// A drive pedal's kind and knobs; whether anything changed.
pub(super) fn drive_knobs(ui: &mut egui::Ui, block: &mut BlockSetting) -> bool {
    let current = block.drive_kind.kind();
    let mut picked = None;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        let describe = |kind: DriveKind| (kind.label(), drive_tip(DriveKindSetting::of(kind)));
        picked = kind_column(ui, "Guitar pedals", &DriveKind::GUITAR, current, describe);
        ui.add_space(4.0);
        picked = kind_column(ui, "Bass pedals", &DriveKind::BASS, current, describe).or(picked);
    });
    let mut changed = false;
    if let Some(kind) = picked
        && kind != current
    {
        block.drive_kind = DriveKindSetting::of(kind);
        changed = true;
    }
    let kind = block.drive_kind.kind();
    let drive_tip = match kind {
        DriveKind::Overdrive => {
            "How hard the pedal clips what lies above Tight's low cut (the lows below it pass \
             clean). In front of a lead amp keep it low and raise Level."
        }
        DriveKind::Distortion => "How hard the pedal clips: from a gritty edge to a thick fuzz.",
        DriveKind::BassDrive => {
            "How hard the growl clips: what lies above Tight, made brighter first (the clank)."
        }
    };
    changed |= round_knob(
        ui,
        &mut block.drive,
        knob_ranges::AMP,
        knobs::DRIVE,
        "",
        0.3,
        false,
        drive_tip,
    )
    .changed;
    if kind.has_blend() {
        changed |= round_knob(
            ui,
            &mut block.drive_blend,
            knob_ranges::AMP,
            knobs::BLEND,
            "",
            0.5,
            false,
            "The clean bass against the growl: 0 the clean bass alone, 1 the growl alone. \
             The low end of the clean half stays whole.",
        )
        .changed;
    }
    let tight_tip = match kind {
        DriveKind::Overdrive => {
            "How much of the low end stays out of the clipping: 1 tight, the classic pedal \
             (only the mids and highs are driven: a tight but thin chug); 0 loose, the low \
             mids and the chug's body are driven too."
        }
        DriveKind::Distortion => {
            "How much of the low end is cut before the clipping: 1 tight and focused, 0 loose \
             and woolly."
        }
        DriveKind::BassDrive => {
            "Where the growl starts: up, only the upper mids and the clank growl; down, the low \
             mids growl too."
        }
    };
    changed |= round_knob(
        ui,
        &mut block.drive_tight,
        knob_ranges::AMP,
        knobs::TIGHT,
        "",
        0.5,
        false,
        tight_tip,
    )
    .changed;
    changed |= round_knob(
        ui,
        &mut block.tone,
        knob_ranges::AMP,
        knobs::TONE,
        "",
        0.5,
        false,
        if kind.has_blend() {
            "The growl's tone: 0 dark, 1 bright (the clean bass is not touched)."
        } else {
            "The pedal's tone: 0 dark, 1 bright."
        },
    )
    .changed;
    changed |= round_knob(
        ui,
        &mut block.gain_db,
        knob_ranges::LEVEL,
        knobs::LEVEL,
        " dB",
        0.0,
        false,
        "The pedal's output: how hard it hits what follows.",
    )
    .changed;
    changed
}

/// The deepest gain reduction the meter shows, in dB.
pub(super) const METER_FLOOR_DB: f32 = 20.0;

/// What each ratio is, for its tooltip.
fn ratio_tip(ratio: CompRatioSetting) -> &'static str {
    match ratio {
        CompRatioSetting::Four => "4:1, soft and early: gentle control, the most natural.",
        CompRatioSetting::Eight => "8:1: the classic all-round setting for guitar and vocals.",
        CompRatioSetting::Twelve => "12:1: firm, for a part that has to sit still.",
        CompRatioSetting::Twenty => "20:1: nearly a limiter, hard and tight.",
        CompRatioSetting::All => {
            "Every button in at once (the famous trick): harder than 20, overshooting, \
             gritty. The parallel bus's slam."
        }
    }
}

/// What each compressor type is, for its tooltip.
fn model_tip(model: CompModelSetting) -> &'static str {
    match model {
        CompModelSetting::Fet => {
            "A FET compressor, after the 1176 family: very fast, punchy and a little \
             colored. For picked parts, a snappy bass, the drums' slam."
        }
        CompModelSetting::Opto => {
            "An optical levelling amplifier, after the LA-3A family: slow and smooth, it \
             evens a part out without being heard. For bass and clean guitars."
        }
        CompModelSetting::Bus => {
            "A console's bus compressor, after the G Master Buss family: clean, stepped \
             controls, the glue on a whole mix or a drum kit."
        }
    }
}

/// The height of the live spectrum and the frequencies its ends show.
const SPECTRUM_HEIGHT: f32 = 82.0;
const SPECTRUM_LOW_HZ: f32 = 20.0;
const SPECTRUM_HIGH_HZ: f32 = 20_000.0;

/// Where `frequency` sits across the spectrum: 0 at 20 Hz, 1 at 20 kHz (log scale).
fn spectrum_x(frequency: f32, rect: Rect) -> f32 {
    let share = (frequency.clamp(SPECTRUM_LOW_HZ, SPECTRUM_HIGH_HZ) / SPECTRUM_LOW_HZ).ln()
        / (SPECTRUM_HIGH_HZ / SPECTRUM_LOW_HZ).ln();
    rect.left() + rect.width() * share
}

/// Where `level_db` sits up the spectrum: 0 at full scale, 1 at the floor.
fn spectrum_y(level_db: f32, rect: Rect) -> f32 {
    let share = ((SPECTRUM_TOP_DB - level_db.clamp(SPECTRUM_FLOOR_DB, SPECTRUM_TOP_DB))
        / (SPECTRUM_TOP_DB - SPECTRUM_FLOOR_DB))
        .clamp(0.0, 1.0);
    rect.top() + rect.height() * share
}

/// The live spectrum in the Sound chain window: 20 Hz to 20 kHz on a log scale, from the
/// analyser's floor to full scale. `at_block` says it is a Spectrum block's own place
/// (rather than the compressor's, which draws it right above its controls); both show the
/// signal reaching the block. Bars and their outline show the level of each band; while
/// nothing plays the panel says so instead of drawing an empty grid.
pub(super) fn spectrum_graph(ui: &mut egui::Ui, bands: &[f32; SPECTRUM_BANDS], at_block: bool) {
    let tokens = style::tokens(ui);
    let width = ui.available_width().max(1.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, SPECTRUM_HEIGHT), Sense::hover());
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label("Live spectrum");
        node.set_role(egui::Role::Image);
    });
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, tokens.control.gamma_multiply(0.45));
    painter.rect_stroke(
        rect,
        3.0,
        Stroke::new(1.0, tokens.line),
        egui::StrokeKind::Inside,
    );
    // The frequency grid, log-spaced, with the labels a spectrum usually carries.
    for (hz, label) in [
        (100.0_f32, Some("100")),
        (200.0, None),
        (500.0, None),
        (1_000.0, Some("1k")),
        (2_000.0, None),
        (5_000.0, None),
        (10_000.0, Some("10k")),
    ] {
        let x = spectrum_x(hz, rect);
        painter.line_segment(
            [pos2(x, rect.top()), pos2(x, rect.bottom())],
            Stroke::new(1.0, tokens.line.gamma_multiply(0.7)),
        );
        if let Some(label) = label {
            painter.text(
                pos2(x + 3.0, rect.bottom() - 2.0),
                Align2::LEFT_BOTTOM,
                label,
                FontId::proportional(8.0),
                tokens.text_weak,
            );
        }
    }
    // The level grid, and the labels at its side.
    for (level, label) in [
        (-20.0_f32, Some("-20")),
        (-40.0, Some("-40")),
        (-60.0, Some("-60")),
    ] {
        let y = spectrum_y(level, rect);
        painter.line_segment(
            [pos2(rect.left(), y), pos2(rect.right(), y)],
            Stroke::new(1.0, tokens.line.gamma_multiply(0.7)),
        );
        if let Some(label) = label {
            painter.text(
                pos2(rect.right() - 3.0, y - 1.0),
                Align2::RIGHT_BOTTOM,
                label,
                FontId::proportional(8.0),
                tokens.text_weak,
            );
        }
    }
    let bar_width = rect.width() / SPECTRUM_BANDS.max(1) as f32;
    let mut tops = Vec::with_capacity(SPECTRUM_BANDS);
    for (band, &level) in bands.iter().enumerate() {
        let x = rect.left() + band as f32 * bar_width;
        let top = spectrum_y(level, rect);
        tops.push(pos2(x + 0.5 * bar_width, top));
        let bar = Rect::from_min_max(
            pos2(x + 0.5, top),
            pos2(x + bar_width - 0.5, rect.bottom() - 1.0),
        );
        if bar.height() > 0.5 {
            painter.rect_filled(bar, 1.0, tokens.accent.gamma_multiply(0.5));
        }
    }
    painter.add(egui::Shape::line(
        tops,
        Stroke::new(1.2, tokens.accent.gamma_multiply(0.95)),
    ));
    if bands.iter().all(|level| *level <= SPECTRUM_FLOOR_DB + 0.5) {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Play to see the track's frequencies",
            FontId::proportional(10.0),
            tokens.text_weak,
        );
    }
    response.on_hover_text(if at_block {
        "The sound reaching this block, 20 Hz to 20 kHz: the blocks before it shape it. \
         Play the song to see it move."
    } else {
        "The sound reaching this compressor, 20 Hz to 20 kHz: the blocks before it shape \
         it. Play the song to see it move."
    });
}

/// A compressor's type and that type's controls, and its gain-reduction meter (as far
/// down as the track's compressor turns it, `reduction` dB); whether anything changed. Its
/// live spectrum is drawn above, by the Sound chain editor.
pub(super) fn compressor_knobs(
    ui: &mut egui::Ui,
    block: &mut BlockSetting,
    reduction: f32,
) -> bool {
    let mut changed = false;
    let items: Vec<(&str, &str, &str, bool)> = CompModelSetting::ALL
        .iter()
        .map(|model| (model.label(), model.label(), model_tip(*model), true))
        .collect();
    let chosen = CompModelSetting::ALL
        .iter()
        .position(|model| *model == block.comp_model)
        .unwrap_or(0);
    if let Some(index) = super::tiles::segments_with_tips_vertical(ui, &items, chosen)
        && let Some(model) = CompModelSetting::ALL.get(index)
    {
        block.comp_model = *model;
        changed = true;
    }
    ui.add_space(8.0);
    changed |= match block.comp_model {
        CompModelSetting::Fet => fet_knobs(ui, block),
        CompModelSetting::Opto => opto_knobs(ui, block),
        CompModelSetting::Bus => bus_knobs(ui, block),
    };
    changed |= mix_knob(ui, block);
    gain_reduction_meter(ui, reduction);
    changed
}

/// The CA-76's ratio buttons, input and output, attack and release.
fn fet_knobs(ui: &mut egui::Ui, block: &mut BlockSetting) -> bool {
    let mut changed = false;
    let items: Vec<(&str, &str, &str, bool)> = CompRatioSetting::ALL
        .iter()
        .map(|ratio| (ratio.label(), ratio.label(), ratio_tip(*ratio), true))
        .collect();
    let chosen = CompRatioSetting::ALL
        .iter()
        .position(|ratio| *ratio == block.comp_ratio)
        .unwrap_or(0);
    if let Some(index) = super::tiles::segments_with_tips_vertical(ui, &items, chosen)
        && let Some(ratio) = CompRatioSetting::ALL.get(index)
    {
        block.comp_ratio = *ratio;
        changed = true;
    }
    ui.add_space(4.0);
    changed |= round_knob(
        ui,
        &mut block.input_db,
        knob_ranges::COMP_GAIN,
        knobs::INPUT,
        " dB",
        0.0,
        false,
        "How hard the signal is driven into the fixed threshold: more input, more \
         compression (and more of the FET's color).",
    )
    .changed;
    changed |= round_knob(
        ui,
        &mut block.gain_db,
        knob_ranges::COMP_GAIN,
        knobs::OUTPUT,
        " dB",
        0.0,
        false,
        "The make-up gain: brings back what the compression took off.",
    )
    .changed;
    changed |= round_knob(
        ui,
        &mut block.attack_ms,
        knob_ranges::ATTACK,
        knobs::ATTACK,
        " ms",
        0.3,
        true,
        "How quickly it clamps down: fast keeps the pick's click out of the way, slower \
         lets the attack through.",
    )
    .changed;
    changed |= round_knob(
        ui,
        &mut block.release_ms,
        knob_ranges::RELEASE,
        knobs::RELEASE,
        " ms",
        300.0,
        true,
        "How quickly it lets go; it slows by itself after a long squeeze, so a held part \
         breathes instead of pumping.",
    )
    .changed;
    changed
}

/// The OC-3's Compress/Limit switch, Peak Reduction and Gain.
fn opto_knobs(ui: &mut egui::Ui, block: &mut BlockSetting) -> bool {
    let mut changed = false;
    let items = [
        (
            "Comp",
            "Compress",
            "Compress: about 3:1 with a wide knee, the smooth levelling it is known for.",
            true,
        ),
        (
            "Limit",
            "Limit",
            "Limit: about 10:1 and firmer, to hold the peaks of a part down.",
            true,
        ),
    ];
    let chosen = usize::from(block.comp_limit);
    if let Some(index) = super::tiles::segments_with_tips_vertical(ui, &items, chosen) {
        block.comp_limit = index == 1;
        changed = true;
    }
    ui.add_space(4.0);
    changed |= round_knob(
        ui,
        &mut block.input_db,
        knob_ranges::COMP_GAIN,
        knobs::PEAK_RED,
        " dB",
        0.0,
        false,
        "Peak Reduction: how hard the signal is driven into the light cell. The cell \
         clamps down in about 10 ms and lets go in two stages: half at once, the rest \
         over a second or more, longer the longer it worked.",
    )
    .changed;
    changed |= round_knob(
        ui,
        &mut block.gain_db,
        knob_ranges::COMP_GAIN,
        knobs::GAIN,
        " dB",
        0.0,
        false,
        "The output gain: brings back what the levelling took off.",
    )
    .changed;
    changed
}

/// The GB-4's ratio switch, threshold, attack and release steps and make-up.
fn bus_knobs(ui: &mut egui::Ui, block: &mut BlockSetting) -> bool {
    let mut changed = false;
    let ratio_tip = "The ratio: 2 glues a mix gently, 4 is the classic bus setting, 10 \
                     holds a part hard.";
    let items: Vec<(&str, &str, &str, bool)> = BusRatioSetting::ALL
        .iter()
        .map(|ratio| (ratio.label(), ratio.label(), ratio_tip, true))
        .collect();
    let chosen = BusRatioSetting::ALL
        .iter()
        .position(|ratio| *ratio == block.bus_ratio)
        .unwrap_or(0);
    if let Some(index) = super::tiles::segments_with_tips_vertical(ui, &items, chosen)
        && let Some(ratio) = BusRatioSetting::ALL.get(index)
    {
        block.bus_ratio = *ratio;
        changed = true;
    }
    ui.add_space(4.0);
    changed |= round_knob(
        ui,
        &mut block.comp_threshold_db,
        knob_ranges::THRESHOLD,
        knobs::THRESHOLD,
        " dB",
        -12.0,
        false,
        "The level (dBFS) above which it compresses: lower, more compression. A few dB \
         of reduction on the loudest parts is the usual glue.",
    )
    .changed;
    changed |= round_knob(
        ui,
        &mut block.gain_db,
        knob_ranges::COMP_GAIN,
        knobs::MAKE_UP,
        " dB",
        0.0,
        false,
        "The make-up gain: brings back what the compression took off.",
    )
    .changed;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
        ui.label(RichText::new("Attack ms").small());
        let items: Vec<(&str, &str, &str, bool)> = BusAttackSetting::ALL
            .iter()
            .map(|step| {
                (
                    step.label(),
                    step.label(),
                    "How quickly it clamps down: 10 or 30 ms let the drums' hits through, \
                     the fastest steps catch every peak.",
                    true,
                )
            })
            .collect();
        let chosen = BusAttackSetting::ALL
            .iter()
            .position(|step| *step == block.bus_attack)
            .unwrap_or(0);
        if let Some(index) = super::tiles::segments_compact_with_tips(ui, &items, chosen)
            && let Some(step) = BusAttackSetting::ALL.get(index)
        {
            block.bus_attack = *step;
            changed = true;
        }
        ui.label(RichText::new("Release s").small());
        let items: Vec<(&str, &str, &str, bool)> = BusReleaseSetting::ALL
            .iter()
            .map(|step| {
                (
                    step.label(),
                    step.label(),
                    "How quickly it lets go. Auto: quickly after a short peak, slowly after \
                     a long squeeze, so a mix breathes without pumping.",
                    true,
                )
            })
            .collect();
        let chosen = BusReleaseSetting::ALL
            .iter()
            .position(|step| *step == block.bus_release)
            .unwrap_or(0);
        if let Some(index) = super::tiles::segments_compact_with_tips(ui, &items, chosen)
            && let Some(step) = BusReleaseSetting::ALL.get(index)
        {
            block.bus_release = *step;
            changed = true;
        }
    });
    changed
}

/// Every compressor type's Mix.
fn mix_knob(ui: &mut egui::Ui, block: &mut BlockSetting) -> bool {
    round_knob(
        ui,
        &mut block.mix,
        knob_ranges::MIX,
        knobs::MIX,
        "",
        1.0,
        false,
        "The share of the compressed signal: 1 all of it, 0.5 the dry signal blended back \
         in (parallel compression).",
    )
    .changed
}

/// The gain-reduction needle, as a horizontal bar: 0 dB at the left, as far down as
/// [`METER_FLOOR_DB`] at the right, filled from the left.
fn gain_reduction_meter(ui: &mut egui::Ui, reduction: f32) {
    let tokens = style::tokens(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(150.0, 14.0), Sense::hover());
    let reduction = if reduction.is_finite() {
        reduction.clamp(-METER_FLOOR_DB, 0.0)
    } else {
        0.0
    };
    ui.painter().rect_filled(rect, 3.0, tokens.panel);
    ui.painter().rect_stroke(
        rect,
        3.0,
        Stroke::new(1.0, tokens.line),
        egui::StrokeKind::Inside,
    );
    let filled = rect.width() * (-reduction / METER_FLOOR_DB);
    if filled > 0.5 {
        let bar = Rect::from_min_size(rect.min, vec2(filled, rect.height()));
        ui.painter().rect_filled(bar, 3.0, tokens.solo);
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        format!("{reduction:.1} dB"),
        FontId::proportional(9.0),
        tokens.text,
    );
    response.on_hover_text(
        "The compressor's gain reduction: how far it turns the signal down right now",
    );
}

/// A chorus's knobs: its speed, its swing and, unless it runs all wet (a bus), the mix
/// under the dry sound.
/// The knobs of a gate block: where it opens and how fast it closes.
pub(super) fn gate_knobs(ui: &mut egui::Ui, block: &mut BlockSetting) -> bool {
    let defaults = gscore_guitar::GateKnobs::default();
    let mut changed = round_knob(
        ui,
        &mut block.gate_threshold_db,
        knob_ranges::GATE_THRESHOLD,
        knobs::THRESHOLD,
        " dB",
        defaults.threshold_db,
        false,
        "Where the gate opens: below it the pauses go quiet. Set it just above the hiss \
         between notes, below the softest note you play.",
    )
    .changed;
    changed |= round_knob(
        ui,
        &mut block.gate_release_ms,
        knob_ranges::GATE_RELEASE,
        knobs::RELEASE,
        " ms",
        defaults.release_ms,
        true,
        "How fast the gate closes once a note has died: short cuts off tails, long lets \
         them fade.",
    )
    .changed;
    changed
}

/// The knobs of a tremolo block.
pub(super) fn tremolo_knobs(ui: &mut egui::Ui, block: &mut BlockSetting) -> bool {
    let defaults = gscore_guitar::TremoloKnobs::default();
    let mut changed = round_knob(
        ui,
        &mut block.tremolo_rate,
        knob_ranges::TREMOLO_RATE,
        knobs::RATE,
        " Hz",
        defaults.rate_hz,
        true,
        "How fast the volume pulses.",
    )
    .changed;
    changed |= round_knob(
        ui,
        &mut block.tremolo_depth,
        knob_ranges::DEPTH,
        knobs::DEPTH,
        "",
        defaults.depth,
        false,
        "How deep the volume dips: 0 not at all, 1 down to silence.",
    )
    .changed;
    changed
}

/// The knob shows the track level until the sound has its own override.
pub(super) fn send_knobs(ui: &mut egui::Ui, block: &mut BlockSetting, track: [u8; 3]) -> bool {
    let mut changed = false;
    ui.label(
        "Turn a knob to send from here. Follow track uses the track’s normal send after the chain.",
    );
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 28.0;
        for ((name, level), inherited) in ["Reverb", "Comp", "Chorus"]
            .into_iter()
            .zip(&mut block.sends)
            .zip(track)
        {
            ui.push_id(name, |ui| {
                ui.vertical(|ui| {
                    let mut follow = level.is_none();
                    let mut percent =
                        f32::from(level.unwrap_or(inherited).min(127)) * 100.0 / 127.0;
                    let edit = round_knob(
                        ui,
                        &mut percent,
                        (0.0, 100.0),
                        name,
                        "%",
                        0.0,
                        false,
                        "Send to this bus from here. Zero keeps this sound dry.",
                    );
                    if edit.changed {
                        *level = Some((percent.clamp(0.0, 100.0) * 1.27).round() as u8);
                        follow = false;
                        changed = true;
                    }
                    if ui.checkbox(&mut follow, "Follow track").changed() {
                        *level = (!follow).then_some(inherited);
                        changed = true;
                    }
                });
            });
        }
    });
    changed
}

/// The knobs of a phaser block.
pub(super) fn phaser_knobs(ui: &mut egui::Ui, block: &mut BlockSetting, all_wet: bool) -> bool {
    let defaults = gscore_guitar::PhaserKnobs::default();
    let mut changed = round_knob(
        ui,
        &mut block.phaser_rate,
        knob_ranges::MOD_RATE,
        knobs::RATE,
        " Hz",
        defaults.rate_hz,
        true,
        "How fast the notches sweep up and down.",
    )
    .changed;
    changed |= round_knob(
        ui,
        &mut block.phaser_depth,
        knob_ranges::DEPTH,
        knobs::DEPTH,
        "",
        defaults.depth,
        false,
        "How far they sweep: 0 still, 1 from the lows to the upper mids.",
    )
    .changed;
    changed |= round_knob(
        ui,
        &mut block.phaser_feedback,
        knob_ranges::PHASER_FEEDBACK,
        knobs::FEEDBACK,
        "",
        defaults.feedback,
        false,
        "How much goes round again: more is a deeper, more vocal sweep.",
    )
    .changed;
    if !all_wet {
        changed |= round_knob(
            ui,
            &mut block.mix,
            knob_ranges::MIX,
            knobs::MIX,
            "",
            defaults.mix,
            false,
            "How much of the phased sound under the dry: 0.5 gives the deepest notches.",
        )
        .changed;
    }
    changed
}

/// The knobs of a flanger block.
pub(super) fn flanger_knobs(ui: &mut egui::Ui, block: &mut BlockSetting, all_wet: bool) -> bool {
    let defaults = gscore_guitar::FlangerKnobs::default();
    let mut changed = round_knob(
        ui,
        &mut block.flanger_rate,
        knob_ranges::MOD_RATE,
        knobs::RATE,
        " Hz",
        defaults.rate_hz,
        true,
        "How fast the sweep goes up and down.",
    )
    .changed;
    changed |= round_knob(
        ui,
        &mut block.flanger_depth,
        knob_ranges::FLANGER_DEPTH,
        knobs::DEPTH,
        " ms",
        defaults.depth_ms,
        false,
        "How far the short delay sweeps: more is a wider jet.",
    )
    .changed;
    changed |= round_knob(
        ui,
        &mut block.flanger_feedback,
        knob_ranges::FLANGER_FEEDBACK,
        knobs::FEEDBACK,
        "",
        defaults.feedback,
        false,
        "How much comes back: up for a ringing, metallic jet, below 0 for a hollow one.",
    )
    .changed;
    if !all_wet {
        changed |= round_knob(
            ui,
            &mut block.mix,
            knob_ranges::MIX,
            knobs::MIX,
            "",
            defaults.mix,
            false,
            "How much of the delayed sound under the dry: 0.5 gives the deepest sweep.",
        )
        .changed;
    }
    changed
}

pub(super) fn chorus_knobs(ui: &mut egui::Ui, block: &mut BlockSetting, all_wet: bool) -> bool {
    let mut changed = round_knob(
        ui,
        &mut block.chorus_rate,
        knob_ranges::CHORUS_RATE,
        knobs::RATE,
        " Hz",
        0.6,
        true,
        "How fast the chorus swings: slow for a wide, dreamy drift, fast for a shiver.",
    )
    .changed;
    changed |= round_knob(
        ui,
        &mut block.chorus_depth,
        knob_ranges::CHORUS_DEPTH,
        knobs::DEPTH,
        " ms",
        3.0,
        false,
        "How far the delay swings: more is a wider, more obviously doubled sound.",
    )
    .changed;
    if !all_wet {
        changed |= round_knob(
            ui,
            &mut block.mix,
            knob_ranges::MIX,
            knobs::MIX,
            "",
            0.5,
            false,
            "How much of the chorus under the dry sound: 0 none, 1 only the chorus.",
        )
        .changed;
    }
    changed
}
