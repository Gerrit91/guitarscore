//! A pitch block's knobs in the Sound chain window.

use gscore_guitar::{PitchKnobs, knob_ranges};
use gscore_sound_state::labels as knobs;

use super::string_sound::{round_knob, stepped_knob};
use crate::chain_settings::{BlockSetting, PitchSetting};

/// The most semitones either way.
const MOST: i32 = PitchKnobs::MAX_SEMITONES as i32;

/// `-1 st`, `+7 st +10 ct`, `0 st`: what the block's box says.
pub(super) fn shift_text(pitch: PitchSetting) -> String {
    let signed = |value: f32| match value.round() as i32 {
        0 => "0".to_owned(),
        value => format!("{value:+}"),
    };
    let semitones = format!("{} st", signed(pitch.semitones));
    if pitch.cents.round() == 0.0 {
        semitones
    } else {
        format!("{semitones} {} ct", signed(pitch.cents))
    }
}

/// A pitch block's knobs; whether anything changed.
pub(super) fn pitch_knobs(ui: &mut egui::Ui, block: &mut BlockSetting, all_wet: bool) -> bool {
    let defaults = PitchKnobs::default();
    let mut pitch = block.pitch.unwrap_or_default();
    let steps: Vec<String> = (-MOST..=MOST)
        .map(|step| match step {
            0 => "0".to_owned(),
            step => format!("{step:+}"),
        })
        .collect();
    let names: Vec<&str> = steps.iter().map(String::as_str).collect();
    let place = |semitones: f32| {
        let step = semitones.round() as i32;
        usize::try_from(step.clamp(-MOST, MOST).saturating_add(MOST)).unwrap_or(0)
    };
    let mut index = place(pitch.semitones);
    let mut changed = false;
    let tips = [
        "The cleanest sound, for playback: the other tracks wait for it. Played live, it comes \
         about 40 ms after your hands",
        "For playing through: pick strokes come within about 5 ms. How late the rest is follows \
         from the track's lowest string, about 8 ms on a guitar in E. Full chords sound rougher \
         the further they are shifted",
    ];
    let [smooth, live] = PitchSetting::MODES;
    let items = [(smooth, smooth, tips[0], true), (live, live, tips[1], true)];
    if let Some(index) =
        super::tiles::segments_with_tips_vertical(ui, &items, usize::from(pitch.live))
        && (index == 1) != pitch.live
    {
        pitch.live = index == 1;
        changed = true;
    }
    ui.add_space(6.0);
    if stepped_knob(
        ui,
        &mut index,
        &names,
        knobs::SEMITONES,
        place(defaults.semitones),
        "How many semitones higher or lower the track sounds: -1 plays a standard tuning in E \
         flat, -12 an octave down. In playback it stays in time with the other tracks.",
    )
    .changed
    {
        pitch.semitones = i32::try_from(index).unwrap_or(0).saturating_sub(MOST) as f32;
        changed = true;
    }
    changed |= round_knob(
        ui,
        &mut pitch.cents,
        (-PitchKnobs::MAX_CENTS, PitchKnobs::MAX_CENTS),
        knobs::CENTS,
        " ct",
        defaults.cents,
        false,
        "Hundredths of a semitone on top: a few with the mix at half thicken the sound.",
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
            "How much of the shifted sound: 1 only that, below it the dry guitar sounds too (at \
             -12 an octave pedal).",
        )
        .changed;
    }
    if changed {
        block.pitch = Some(pitch);
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_box_says_how_far_it_shifts() {
        let text = |semitones, cents| {
            shift_text(PitchSetting {
                semitones,
                cents,
                live: false,
            })
        };
        assert_eq!(text(-1.0, 0.0), "-1 st");
        assert_eq!(text(0.0, 0.0), "0 st");
        assert_eq!(text(7.0, -10.0), "+7 st -10 ct");
    }
}
