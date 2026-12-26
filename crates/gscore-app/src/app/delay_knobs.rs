//! A delay block's knobs in the Sound chain window: its time (a note value synced to the
//! song's tempo, or free in milliseconds; one for both sides, or in stereo one for each),
//! feedback, echo level, cuts, ping-pong, dirt and ducking.

use gscore_guitar::{DelayNote, knob_ranges};

use super::string_sound::{round_knob, stepped_knob};
use crate::chain_settings::{BlockSetting, DelayNoteSetting, DelayRight};
use gscore_sound_state::labels as knobs;

/// The note values as the Time knob turns through them: short to long.
fn notes() -> [DelayNote; 10] {
    let mut notes = DelayNote::ALL;
    notes.sort_by(|one, other| one.quarters().total_cmp(&other.quarters()));
    notes
}

/// One Time knob: through the note values while synced, else in milliseconds.
fn time_knob(
    ui: &mut egui::Ui,
    sync: bool,
    note: &mut DelayNoteSetting,
    ms: &mut f32,
    label: &str,
) -> bool {
    if !sync {
        return round_knob(
            ui,
            ms,
            knob_ranges::DELAY_MS,
            label,
            " ms",
            350.0,
            true,
            "The time between echoes, in milliseconds.",
        )
        .changed;
    }
    note_knob(
        ui,
        note,
        label,
        DelayNote::default(),
        "The time between echoes, as a note value at the song's tempo. A dot is a dotted note \
         (1/8.: the classic rhythmic echo between the beats), T a triplet.",
    )
}

/// A knob through the note values; whether it was turned.
pub(super) fn note_knob(
    ui: &mut egui::Ui,
    note: &mut DelayNoteSetting,
    label: &str,
    default: DelayNote,
    tip: &str,
) -> bool {
    let notes = notes();
    let names = notes.map(DelayNote::label);
    let place = |wanted: DelayNote| notes.iter().position(|note| *note == wanted).unwrap_or(0);
    let mut index = place(note.note());
    let edit = stepped_knob(ui, &mut index, &names, label, place(default), tip);
    if edit.changed
        && let Some(chosen) = notes.get(index)
    {
        *note = (*chosen).into();
    }
    edit.changed
}

/// The delay's time: Sync or Free, Mono or Stereo (the right side with a time of its
/// own), then the Time knobs.
fn time(ui: &mut egui::Ui, block: &mut BlockSetting) -> bool {
    let mut changed = false;
    let items = [
        (
            "Sync",
            "Sync",
            "The time is a note value at the song's tempo: it follows tempo changes and the \
             playback speed",
            true,
        ),
        ("Free", "Free", "The time in milliseconds", true),
    ];
    let chosen = usize::from(!block.delay_sync);
    if let Some(index) = super::tiles::segments_with_tips_vertical(ui, &items, chosen) {
        let sync = index == 0;
        if sync != block.delay_sync {
            block.delay_sync = sync;
            changed = true;
        }
    }
    ui.add_space(6.0);
    let items = [
        ("Mono", "Mono", "Left and right echo at the same time", true),
        (
            "Stereo",
            "Stereo",
            "Left and right each have their own time. Back to Mono, both take the left one",
            true,
        ),
    ];
    let mono = block.delay_right.is_none();
    if let Some(index) = super::tiles::segments_with_tips_vertical(ui, &items, usize::from(!mono))
        && (index == 0) != mono
    {
        // The right starts at the time both had.
        block.delay_right = mono.then_some(DelayRight {
            note: block.delay_note,
            ms: block.delay_ms,
        });
        changed = true;
    }
    ui.add_space(6.0);
    let label = if block.delay_right.is_none() {
        knobs::TIME
    } else {
        knobs::TIME_LEFT
    };
    changed |= time_knob(
        ui,
        block.delay_sync,
        &mut block.delay_note,
        &mut block.delay_ms,
        label,
    );
    if let Some(right) = &mut block.delay_right {
        changed |= time_knob(
            ui,
            block.delay_sync,
            &mut right.note,
            &mut right.ms,
            knobs::TIME_RIGHT,
        );
    }
    // The times have a row of their own: Stereo moves none of the other knobs.
    ui.end_row();
    changed
}

/// A delay's knobs; whether anything changed.
pub(super) fn delay_knobs(ui: &mut egui::Ui, block: &mut BlockSetting) -> bool {
    let mut changed = time(ui, block);
    for (value, range, name, unit, default, log, tip) in [
        (
            &mut block.delay_feedback,
            knob_ranges::FEEDBACK,
            knobs::FEEDBACK,
            "",
            0.35,
            false,
            "How much of each echo comes back as the next: 0 a single echo, high a long \
             trail.",
        ),
        (
            &mut block.mix,
            knob_ranges::MIX,
            knobs::LEVEL,
            "",
            0.35,
            false,
            "How loud the echoes are under the guitar (the guitar itself stays as it is).",
        ),
        (
            &mut block.low_cut,
            knob_ranges::LOW_CUT,
            knobs::LOW_CUT,
            " Hz",
            120.0,
            true,
            "The echoes lose their lows below this, more with every repeat: they stay out of \
             the bass's way.",
        ),
        (
            &mut block.high_cut,
            knob_ranges::HIGH_CUT,
            knobs::HIGH_CUT,
            " Hz",
            6_000.0,
            true,
            "The echoes lose their highs above this, more with every repeat: lower is \
             darker and sits further back.",
        ),
        (
            &mut block.width,
            knob_ranges::WIDTH,
            knobs::PING_PONG,
            "",
            0.0,
            false,
            "0: the echoes stay in the middle; 1: they bounce from left to right.",
        ),
        (
            &mut block.delay_dirt,
            knob_ranges::MIX,
            knobs::DIRT,
            "",
            0.0,
            false,
            "A warm tube saturation on the echoes, rougher with every repeat; the guitar itself \
             stays clean.",
        ),
        (
            &mut block.delay_ducking,
            knob_ranges::MIX,
            knobs::DUCKING,
            "",
            0.0,
            false,
            "How far the echoes step back while you play; they come up again in the pauses. 0 \
             leaves them as they are.",
        ),
    ] {
        changed |= round_knob(ui, value, range, name, unit, default, log, tip).changed;
    }
    changed
}
