//! Readable values for the sound block: number formatting and the knobs of each block,
//! shared by `sound_text` and the diff.

use gscore_guitar::BANDS;
use gscore_model::FieldChange;

use crate::chain_settings::{
    BlockChoice, BlockSetting, ChainSetting, CompModelSetting, ExternalMode, PluginBlock,
};
use crate::labels;
use crate::settings::{PickupSetting, PluckSetting, StringSound};

/// A unit for a readable number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unit {
    Db,
    Ms,
    Hz,
    Seconds,
    Cents,
    Times,
}

/// A float as a person reads it: no long tails, at most two decimals (more for very small
/// numbers), one decimal for whole numbers below 1000 so `6.0` stays `6.0`.
pub(crate) fn number(value: f32) -> String {
    if value.is_nan() {
        return "not a number".to_owned();
    }
    if value.is_infinite() {
        return if value.is_sign_positive() {
            "infinity".to_owned()
        } else {
            "-infinity".to_owned()
        };
    }
    let value = if value == 0.0 { 0.0 } else { value };
    let abs = value.abs();
    if abs < 0.0001 && abs > 0.0 {
        return format!("{value:.6}");
    }
    let digits: usize = if abs < 0.01 && abs > 0.0 { 5 } else { 2 };
    let factor = if digits == 5 { 100_000.0 } else { 100.0 };
    let rounded = (value * factor).round() / factor;
    if rounded.fract() == 0.0 {
        if abs < 10.0 {
            return format!("{rounded:.1}");
        }
        return format!("{rounded:.0}");
    }
    let mut text = format!("{rounded:.digits$}");
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.push('0');
    }
    text
}

/// A value with a unit.
pub(crate) fn with_unit(value: f32, unit: Unit) -> String {
    match unit {
        Unit::Db => format!("{} dB", number(value)),
        Unit::Ms => format!("{} ms", number(value)),
        Unit::Hz => format!("{} Hz", number(value)),
        Unit::Seconds => format!("{} s", number(value)),
        Unit::Cents => format!("{} ct", number(value)),
        Unit::Times => format!("{}×", number(value)),
    }
}

/// A 0..1 mix value as a percentage ("25 %").
pub(crate) fn percent(value: f32) -> String {
    let percent = value * 100.0;
    if !percent.is_finite() {
        return number(percent);
    }
    if (percent - percent.round()).abs() < 0.05 {
        let whole = percent.round();
        let whole = if whole == 0.0 { 0.0 } else { whole };
        format!("{whole:.0} %")
    } else {
        format!("{} %", number(percent))
    }
}

/// A flag as a word.
pub(crate) fn flag(value: bool) -> String {
    if value { "true" } else { "false" }.to_owned()
}

/// `label = value` lines for one block, with a prefix (for `sound_text`).
pub(crate) fn block_lines(prefix: &str, block: &BlockSetting, lines: &mut Vec<String>) {
    if block.choice == BlockChoice::Empty {
        return;
    }
    lines.push(format!("{prefix} = {}", block_label(block)));
    for (key, value) in block_entries(block) {
        lines.push(format!("{prefix} {key} = {value}"));
    }
}

/// `label = value` lines for a chain, with a prefix (for `sound_text`).
pub(crate) fn chain_lines(prefix: &str, chain: &ChainSetting, lines: &mut Vec<String>) {
    for (index, block) in chain.blocks.iter().enumerate() {
        if block.choice == BlockChoice::Empty {
            continue;
        }
        let slot = index.saturating_add(1);
        lines.push(format!("{prefix} slot {slot} = {}", block_label(block)));
        for (key, value) in block_entries(block) {
            lines.push(format!("{prefix} slot {slot} {key} = {value}"));
        }
    }
    if chain.output_db != 0.0 {
        lines.push(format!(
            "{prefix} output = {}",
            with_unit(chain.output_db, Unit::Db)
        ));
    }
}

/// A one-line description of a chain, for comparing a drum part's or further sound's chain.
pub(crate) fn chain_summary(chain: &ChainSetting) -> String {
    let mut parts = Vec::new();
    for (index, block) in chain.blocks.iter().enumerate() {
        if block.choice == BlockChoice::Empty {
            continue;
        }
        let mut values: Vec<String> = block_entries(block)
            .into_iter()
            .filter(|(key, _)| *key != labels::BYPASS)
            .map(|(key, value)| format!("{key} {value}"))
            .collect();
        if block.bypass {
            values.push(format!("{} on", labels::BYPASS));
        }
        let slot = index.saturating_add(1);
        if values.is_empty() {
            parts.push(format!("slot {slot}: {}", block_label(block)));
        } else {
            parts.push(format!(
                "slot {slot}: {} ({})",
                block_label(block),
                values.join(", ")
            ));
        }
    }
    if chain.output_db != 0.0 {
        parts.push(format!("output {}", with_unit(chain.output_db, Unit::Db)));
    }
    if parts.is_empty() {
        "none".to_owned()
    } else {
        parts.join("; ")
    }
}

/// A one-line description of one block.
pub(crate) fn block_summary(block: &BlockSetting) -> String {
    if block.choice == BlockChoice::Empty {
        return "none".to_owned();
    }
    let mut values: Vec<String> = block_entries(block)
        .into_iter()
        .filter(|(key, _)| *key != labels::BYPASS)
        .map(|(key, value)| format!("{key} {value}"))
        .collect();
    if block.bypass {
        values.push(format!("{} on", labels::BYPASS));
    }
    if values.is_empty() {
        block_label(block)
    } else {
        format!("{} ({})", block_label(block), values.join(", "))
    }
}

/// A block's label: the plugin's name for a Plugin block, else the block kind's name.
pub(crate) fn block_label(block: &BlockSetting) -> String {
    if block.choice == BlockChoice::Plugin {
        block
            .plugin
            .as_deref()
            .map(|plugin| {
                let name = plugin.name.trim();
                if name.is_empty() {
                    labels::PLUGIN.to_owned()
                } else {
                    name.to_owned()
                }
            })
            .unwrap_or_else(|| labels::PLUGIN.to_owned())
    } else {
        block.choice.label().to_owned()
    }
}

/// The knobs and settings that matter for `block`'s current kind, as `(label, value)`.
pub(crate) fn block_entries(block: &BlockSetting) -> Vec<(&'static str, String)> {
    let mut entries = Vec::new();
    match block.choice {
        BlockChoice::Empty => return entries,
        BlockChoice::Cabinet | BlockChoice::Room => {
            if block.choice == BlockChoice::Cabinet {
                if let Some(file) = &block.file {
                    entries.push((labels::FILE, file.display().to_string()));
                } else {
                    entries.push((labels::CAB, block.cabinet.label().to_owned()));
                }
            } else if let Some(file) = &block.file {
                entries.push((labels::FILE, file.display().to_string()));
            }
            if block.choice == BlockChoice::Room {
                entries.push((labels::LENGTH, with_unit(block.length, Unit::Times)));
            }
            entries.push((labels::MIX, percent(block.mix)));
            entries.push((labels::GAIN, with_unit(block.gain_db, Unit::Db)));
            entries.push((labels::LOW_CUT, with_unit(block.low_cut, Unit::Hz)));
            entries.push((labels::HIGH_CUT, with_unit(block.high_cut, Unit::Hz)));
            if block.choice == BlockChoice::Room {
                entries.push((labels::WIDTH, number(block.width)));
            }
        }
        BlockChoice::Reverb => {
            entries.push((labels::SIZE, number(block.size)));
            entries.push((labels::DECAY, with_unit(block.decay, Unit::Seconds)));
            entries.push((labels::PRE_DELAY, with_unit(block.pre_delay, Unit::Ms)));
            entries.push((labels::DAMPING, number(block.damping)));
            entries.push((labels::MODULATION, number(block.modulation)));
            entries.push((labels::WIDTH, number(block.width)));
            entries.push((labels::MIX, percent(block.mix)));
            entries.push((labels::LOW_CUT, with_unit(block.low_cut, Unit::Hz)));
            entries.push((labels::HIGH_CUT, with_unit(block.high_cut, Unit::Hz)));
        }
        BlockChoice::Amp => {
            entries.push((labels::TYPE, block.voice.label().to_owned()));
            entries.push((labels::GAIN, number(block.drive)));
            entries.push((labels::BASS, number(block.bass)));
            entries.push((labels::MID, number(block.middle)));
            entries.push((labels::TREBLE, number(block.treble)));
            entries.push((labels::LEVEL, with_unit(block.gain_db, Unit::Db)));
        }
        BlockChoice::Drive => {
            entries.push((labels::TYPE, block.drive_kind.label().to_owned()));
            entries.push((labels::DRIVE, number(block.drive)));
            if block.drive_kind.kind().has_blend() {
                entries.push((labels::BLEND, number(block.drive_blend)));
            }
            entries.push((labels::TIGHT, number(block.drive_tight)));
            entries.push((labels::TONE, number(block.tone)));
            entries.push((labels::LEVEL, with_unit(block.gain_db, Unit::Db)));
        }
        BlockChoice::Compressor => {
            entries.push((labels::TYPE, block.comp_model.label().to_owned()));
            match block.comp_model {
                CompModelSetting::Fet => {
                    entries.push((labels::RATIO, block.comp_ratio.label().to_owned()));
                    entries.push((labels::INPUT, with_unit(block.input_db, Unit::Db)));
                    entries.push((labels::OUTPUT, with_unit(block.gain_db, Unit::Db)));
                    entries.push((labels::ATTACK, with_unit(block.attack_ms, Unit::Ms)));
                    entries.push((labels::RELEASE, with_unit(block.release_ms, Unit::Ms)));
                }
                CompModelSetting::Opto => {
                    entries.push((
                        labels::MODE,
                        if block.comp_limit {
                            "Limit"
                        } else {
                            "Compress"
                        }
                        .to_owned(),
                    ));
                    entries.push((labels::PEAK_RED, with_unit(block.input_db, Unit::Db)));
                    entries.push((labels::GAIN, with_unit(block.gain_db, Unit::Db)));
                }
                CompModelSetting::Bus => {
                    entries.push((labels::RATIO, block.bus_ratio.label().to_owned()));
                    entries.push((
                        labels::THRESHOLD,
                        with_unit(block.comp_threshold_db, Unit::Db),
                    ));
                    entries.push((labels::MAKE_UP, with_unit(block.gain_db, Unit::Db)));
                    entries.push((labels::ATTACK, block.bus_attack.label().to_owned()));
                    entries.push((labels::RELEASE, block.bus_release.label().to_owned()));
                }
            }
            entries.push((labels::MIX, percent(block.mix)));
        }
        BlockChoice::Eq => {
            entries.push((labels::LOW_CUT, with_unit(block.low_cut, Unit::Hz)));
            entries.push((labels::HIGH_CUT, with_unit(block.high_cut, Unit::Hz)));
            for band in 0..BANDS {
                let shape = block
                    .eq_band_shape
                    .get(band)
                    .copied()
                    .unwrap_or(crate::chain_settings::BandShapeSetting::Bell);
                if let Some(freq) = block.eq_band_freq.get(band) {
                    entries.push((labels::eq_freq_label(band), with_unit(*freq, Unit::Hz)));
                }
                if let Some(gain) = block.eq_band_gain.get(band) {
                    entries.push((labels::eq_gain_label(band), with_unit(*gain, Unit::Db)));
                }
                if band == 0 || band.saturating_add(1) == BANDS {
                    entries.push((labels::eq_shape_label(band), shape.label().to_owned()));
                }
                if shape == crate::chain_settings::BandShapeSetting::Bell
                    && let Some(q) = block.eq_band_q.get(band)
                {
                    entries.push((labels::eq_q_label(band), number(*q)));
                }
            }
        }
        BlockChoice::Chorus => {
            entries.push((labels::RATE, with_unit(block.chorus_rate, Unit::Hz)));
            entries.push((labels::DEPTH, with_unit(block.chorus_depth, Unit::Ms)));
            entries.push((labels::MIX, percent(block.mix)));
        }
        BlockChoice::Delay => {
            entries.push((
                labels::SYNC,
                if block.delay_sync { "sync" } else { "free" }.to_owned(),
            ));
            let time = |note: crate::chain_settings::DelayNoteSetting, ms: f32| {
                if block.delay_sync {
                    note.note().label().to_owned()
                } else {
                    with_unit(ms, Unit::Ms)
                }
            };
            let left = time(block.delay_note, block.delay_ms);
            if let Some(right) = block.delay_right {
                entries.push((labels::TIME_LEFT, left));
                entries.push((labels::TIME_RIGHT, time(right.note, right.ms)));
            } else {
                entries.push((labels::TIME, left));
            }
            entries.push((labels::FEEDBACK, number(block.delay_feedback)));
            entries.push((labels::LEVEL, percent(block.mix)));
            entries.push((labels::LOW_CUT, with_unit(block.low_cut, Unit::Hz)));
            entries.push((labels::HIGH_CUT, with_unit(block.high_cut, Unit::Hz)));
            entries.push((labels::PING_PONG, number(block.width)));
            entries.push((labels::DIRT, number(block.delay_dirt)));
            entries.push((labels::DUCKING, number(block.delay_ducking)));
        }
        BlockChoice::Gate => {
            entries.push((
                labels::THRESHOLD,
                with_unit(block.gate_threshold_db, Unit::Db),
            ));
            entries.push((labels::RELEASE, with_unit(block.gate_release_ms, Unit::Ms)));
        }
        BlockChoice::Tremolo => {
            entries.push((labels::RATE, with_unit(block.tremolo_rate, Unit::Hz)));
            entries.push((labels::DEPTH, number(block.tremolo_depth)));
        }
        BlockChoice::Phaser => {
            entries.push((labels::RATE, with_unit(block.phaser_rate, Unit::Hz)));
            entries.push((labels::DEPTH, number(block.phaser_depth)));
            entries.push((labels::FEEDBACK, number(block.phaser_feedback)));
            entries.push((labels::MIX, percent(block.mix)));
        }
        BlockChoice::Wah => {
            let wah = block.wah.unwrap_or_default();
            entries.push((labels::MODE, wah.mode.label().to_owned()));
            entries.push((labels::POSITION, percent(wah.position)));
            entries.push((labels::RANGE, percent(wah.range)));
            entries.push((labels::SENSITIVITY, percent(wah.sensitivity)));
            entries.push((labels::TIME, wah.note.note().label().to_owned()));
            entries.push((labels::RESONANCE, percent(wah.resonance)));
            entries.push((labels::MIX, percent(block.mix)));
        }
        BlockChoice::Pitch => {
            let pitch = block.pitch.unwrap_or_default();
            entries.push((labels::MODE, pitch.mode_label().to_owned()));
            entries.push((labels::SEMITONES, format!("{:+.0}", pitch.semitones)));
            entries.push((labels::CENTS, format!("{:+.0}", pitch.cents)));
            entries.push((labels::MIX, percent(block.mix)));
        }
        BlockChoice::Flanger => {
            entries.push((labels::RATE, with_unit(block.flanger_rate, Unit::Hz)));
            entries.push((labels::DEPTH, with_unit(block.flanger_depth, Unit::Ms)));
            entries.push((labels::FEEDBACK, number(block.flanger_feedback)));
            entries.push((labels::MIX, percent(block.mix)));
        }
        BlockChoice::Spectrum => {}
        BlockChoice::Sends if block.is_external() => {
            if let Some(send) = &block.external {
                let send = send.sanitized();
                entries.push(("Sends to", "hardware effect".to_owned()));
                entries.push(("Mode", send.mode.label().to_owned()));
                entries.push(("Send level", with_unit(send.send_db, Unit::Db)));
                if send.mode != ExternalMode::SendOnly {
                    entries.push(("Return level", with_unit(send.return_db, Unit::Db)));
                }
                if send.mode == ExternalMode::Parallel {
                    entries.push((labels::MIX, percent(send.mix)));
                }
            }
        }
        BlockChoice::Sends => {
            entries.push(("Sends to", "mixer buses".to_owned()));
            for (name, value) in ["Reverb", "Comp", "Chorus"].into_iter().zip(block.sends) {
                entries.push((
                    name,
                    value.map_or_else(|| "Follow track".to_owned(), |v| v.min(127).to_string()),
                ));
            }
        }
        BlockChoice::Plugin => {
            if let Some(plugin) = &block.plugin {
                entries.extend(plugin_entries(plugin));
            }
        }
    }
    entries.push((labels::BYPASS, flag(block.bypass)));
    entries
}

/// The readable settings of a plugin (never its settings blob).
pub(crate) fn plugin_entries(plugin: &PluginBlock) -> Vec<(&'static str, String)> {
    let mut entries = vec![
        (labels::PLUGIN, plugin.name.clone()),
        ("Plugin id", plugin.id.clone()),
        ("Plugin library", plugin.library.display().to_string()),
    ];
    if plugin.state.is_empty() && plugin.values.is_empty() {
        entries.push(("Plugin settings", "defaults".to_owned()));
    } else {
        let bytes = plugin.state_bytes().len();
        entries.push(("Plugin settings", format!("set ({bytes} bytes)")));
        for (id, value) in &plugin.values {
            let number = if value.is_finite() {
                number(*value as f32)
            } else {
                "not a number".to_owned()
            };
            entries.push(("Plugin parameter", format!("{id} = {number}")));
        }
    }
    entries
}

/// The differences between two blocks' knob entries (same block kind, not Plugin).
pub(crate) fn block_change_fields(old: &BlockSetting, new: &BlockSetting) -> Vec<FieldChange> {
    let old_entries = block_entries(old);
    let new_entries = block_entries(new);
    let mut changes = Vec::new();
    for (key, before) in &old_entries {
        match new_entries.iter().find(|(other, _)| other == key) {
            Some((_, after)) if after == before => {}
            Some((_, after)) => changes.push(FieldChange {
                what: key,
                before: before.clone(),
                after: after.clone(),
            }),
            None => {}
        }
    }
    for (key, after) in &new_entries {
        if !old_entries.iter().any(|(other, _)| other == key) {
            changes.push(FieldChange {
                what: key,
                before: "none".to_owned(),
                after: after.clone(),
            });
        }
    }
    changes
}

/// A changed block's entries as `FieldChange`s for an added or removed block.
pub(crate) fn added_block_fields(block: &BlockSetting) -> Vec<FieldChange> {
    block_entries(block)
        .into_iter()
        .map(|(what, after)| FieldChange {
            what,
            before: String::new(),
            after,
        })
        .collect()
}

/// A changed block's entries as `FieldChange`s for a removed block.
pub(crate) fn removed_block_fields(block: &BlockSetting) -> Vec<FieldChange> {
    block_entries(block)
        .into_iter()
        .map(|(what, before)| FieldChange {
            what,
            before,
            after: String::new(),
        })
        .collect()
}

fn pickup_label(pickup: PickupSetting) -> &'static str {
    match pickup {
        PickupSetting::Unset => "default",
        PickupSetting::None => "None",
        PickupSetting::SingleCoil => "Single coil",
        PickupSetting::Humbucker => "Humbucker",
    }
}

fn pluck_label(pluck: PluckSetting) -> &'static str {
    match pluck {
        PluckSetting::Computed => "Computed",
        PluckSetting::Finger => "Fingers",
        PluckSetting::Pick => "Pick",
    }
}

fn optional_number(value: Option<f32>) -> String {
    value.map_or_else(|| "default".to_owned(), number)
}

fn optional_unit(value: Option<f32>, unit: Unit) -> String {
    value.map_or_else(|| "default".to_owned(), |value| with_unit(value, unit))
}

/// The string model's knobs as `(label, value)`; Option fields show "default" when unset.
pub(crate) fn string_sound_entries(sound: &StringSound) -> Vec<(&'static str, String)> {
    vec![
        (labels::SUSTAIN, with_unit(sound.sustain, Unit::Seconds)),
        (labels::SHORTER_WHEN_HIGH, number(sound.sustain_exponent)),
        (
            labels::BRILLIANCE,
            with_unit(sound.brilliance, Unit::Seconds),
        ),
        (
            labels::TREBLE_CORNER,
            optional_unit(sound.treble_corner, Unit::Hz),
        ),
        (labels::STIFFNESS, number(sound.stiffness)),
        (labels::INHARMONICITY, optional_number(sound.inharmonicity)),
        (
            labels::FRETTED_SUSTAIN,
            optional_number(sound.fretted_sustain),
        ),
        (
            labels::STIFFNESS_STRENGTH,
            sound.stiffness_stages.to_string(),
        ),
        (labels::SECOND_VIBRATION, number(sound.second)),
        (labels::DETUNE, with_unit(sound.detune, Unit::Cents)),
        (labels::BRIDGE, number(sound.bridge)),
        (labels::LOW_CUT, with_unit(sound.low_cut, Unit::Hz)),
        (labels::TONE, with_unit(sound.tone, Unit::Hz)),
        (labels::RESONANCE, number(sound.resonance)),
        (labels::LEVEL, number(sound.level)),
        (labels::PICK_POSITION, number(sound.pick_position)),
        (labels::HARDNESS, number(sound.hardness)),
        (labels::ROUNDNESS, number(sound.softness)),
        (labels::PICK_NOISE, number(sound.pick_noise)),
        (
            labels::ATTACK_PITCH,
            with_unit(sound.attack_pitch, Unit::Cents),
        ),
        (labels::PALM_MUTE, number(sound.palm_mute)),
        (labels::PALM_BRIDGE, optional_number(sound.palm_bridge)),
        (labels::PICKUP, pickup_label(sound.pickup).to_owned()),
        (labels::PICKUP_POSITION, number(sound.pickup_position)),
        (labels::PICKUP_BLEND, optional_number(sound.pickup_blend)),
        (labels::SECOND_PICKUP, optional_number(sound.second_pickup)),
        (
            labels::FIXED_SPOTS,
            match sound.fixed_spots {
                Some(true) => "Fixed spots".to_owned(),
                Some(false) => labels::MOVING_SPOTS.to_owned(),
                None => "default".to_owned(),
            },
        ),
        (
            labels::PLUCK,
            sound.pluck.map_or_else(
                || "default".to_owned(),
                |pluck| pluck_label(pluck).to_owned(),
            ),
        ),
    ]
}

/// The differences between two string models, knob by knob.
pub fn string_sound_changes(old: &StringSound, new: &StringSound) -> Vec<FieldChange> {
    let old_entries = string_sound_entries(old);
    let new_entries = string_sound_entries(new);
    let mut changes = Vec::new();
    for ((what, before), (_, after)) in old_entries.iter().zip(&new_entries) {
        if before != after {
            changes.push(FieldChange {
                what,
                before: before.clone(),
                after: after.clone(),
            });
        }
    }
    changes
}
