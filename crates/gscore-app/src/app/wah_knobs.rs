//! A wah block's knobs in the Sound chain window: what moves its pedal, and the knobs that
//! say something in that mode.

use gscore_guitar::{WahKnobs, knob_ranges};
use gscore_sound_state::labels as knobs;

use super::string_sound::round_knob;
use crate::chain_settings::{BlockSetting, WahModeSetting};

/// What moves the pedal, as a tip.
fn tip(mode: WahModeSetting) -> &'static str {
    match mode {
        WahModeSetting::Fixed => {
            "The pedal stands still where you set it: a \u{201c}cocked\u{201d} wah"
        }
        WahModeSetting::Touch => {
            "Your picking opens it: hard strokes far, soft ones a little, and it closes as the \
             note fades"
        }
        WahModeSetting::Tempo => "It rocks open and closed in time with the song",
        WahModeSetting::Signs => {
            "It follows the wah signs in the score: o opens it, + closes it, and it stays there \
             until the next sign"
        }
    }
}

/// A wah's knobs; whether anything changed.
pub(super) fn wah_knobs(ui: &mut egui::Ui, block: &mut BlockSetting, all_wet: bool) -> bool {
    let defaults = WahKnobs::default();
    let mut wah = block.wah.unwrap_or_default();
    let mut changed = false;
    let items = WahModeSetting::ALL.map(|mode| (mode.label(), mode.label(), tip(mode), true));
    let chosen = WahModeSetting::ALL
        .iter()
        .position(|mode| *mode == wah.mode)
        .unwrap_or(0);
    if let Some(index) = super::tiles::segments_with_tips_vertical(ui, &items, chosen)
        && let Some(&mode) = WahModeSetting::ALL.get(index)
        && mode != wah.mode
    {
        wah.mode = mode;
        changed = true;
    }
    ui.add_space(6.0);
    let mut share = |ui: &mut egui::Ui, value: &mut f32, name: &str, default: f32, tip: &str| {
        let range = knob_ranges::DEPTH;
        changed |= round_knob(ui, value, range, name, "", default, false, tip).changed;
    };
    let position = match wah.mode {
        WahModeSetting::Fixed => "Where the pedal stands: 0 heel down, dark; 1 toe down, bright.",
        WahModeSetting::Touch | WahModeSetting::Tempo => {
            "Where the pedal starts from: 0 heel down, dark; 1 toe down, bright."
        }
        WahModeSetting::Signs => {
            "Where the pedal stands before the first sign: 0 heel down, dark; 1 toe down, bright."
        }
    };
    share(
        ui,
        &mut wah.position,
        knobs::POSITION,
        defaults.position,
        position,
    );
    match wah.mode {
        WahModeSetting::Fixed => {}
        WahModeSetting::Touch | WahModeSetting::Tempo => share(
            ui,
            &mut wah.range,
            knobs::RANGE,
            defaults.range,
            "How far it opens from there: 1 all the way.",
        ),
        WahModeSetting::Signs => share(
            ui,
            &mut wah.range,
            knobs::RANGE,
            defaults.range,
            "How far apart open and closed are: 1 from heel to toe.",
        ),
    }
    if wah.mode == WahModeSetting::Touch {
        share(
            ui,
            &mut wah.sensitivity,
            knobs::SENSITIVITY,
            defaults.sensitivity,
            "How easily your picking opens it: more, and soft strokes open it too.",
        );
    }
    share(
        ui,
        &mut wah.resonance,
        knobs::RESONANCE,
        defaults.resonance,
        "How narrow and loud its peak is: little is a mild tone sweep, much a sharp quack.",
    );
    if !all_wet {
        share(
            ui,
            &mut block.mix,
            knobs::MIX,
            defaults.mix,
            "How much of the wah's sound: below 1 some of the dry guitar stays under it, which \
             keeps a bass's lows.",
        );
    }
    if wah.mode == WahModeSetting::Tempo {
        changed |= super::delay_knobs::note_knob(
            ui,
            &mut wah.note,
            knobs::TIME,
            defaults.note,
            "How long one rock of the pedal is, open and closed again, as a note value at the \
             song's tempo. A dot is a dotted note, T a triplet.",
        );
    }
    if changed {
        block.wah = Some(wah);
    }
    changed
}
