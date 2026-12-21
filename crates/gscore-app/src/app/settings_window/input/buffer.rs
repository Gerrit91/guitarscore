//! Buffer choices and the stepped monitor output knob. Apply once on release.

use super::{Ui, choice, frames_text};
use crate::app::grid::mixer;

const SIZES: [u32; 9] = [32, 64, 128, 256, 512, 1024, 2048, 4096, 8192];

pub(super) fn picker(
    ui: &mut Ui,
    label: &'static str,
    current: &mut Option<u32>,
    rate: Option<u32>,
) {
    choice(
        ui,
        label,
        current,
        std::iter::once(None).chain(SIZES.map(Some)),
        |frames| frames.map_or_else(|| "Automatic".to_owned(), |n| frames_text(n, rate)),
    );
}

// The mixer knob has 128 positions. Its lowest stop selects Automatic.
fn position(frames: Option<u32>) -> u8 {
    SIZES
        .iter()
        .position(|&n| Some(n) == frames)
        .and_then(|i| u8::try_from(i).ok())
        .map_or(0, |i| i.saturating_add(1).saturating_mul(14))
}

fn selection(value: u8) -> Option<u32> {
    let step = value.saturating_add(7) / 14;
    SIZES.get(usize::from(step.checked_sub(1)?)).copied()
}

pub(super) fn output(
    ui: &mut Ui,
    current: &mut Option<u32>,
    draft: &mut Option<u8>,
    rate: Option<u32>,
) {
    let mut preview = draft.map_or(*current, selection);
    picker(ui, "Monitor output buffer size", &mut preview, rate);
    if draft.is_none() {
        *current = preview;
    }
    let (rect, _) = ui.allocate_exact_size(egui::vec2(26.0, 26.0), egui::Sense::hover());
    let dial = mixer::knob(
        ui,
        rect,
        draft.unwrap_or_else(|| position(*current)),
        ("monitor_output_buffer", 0),
        "Monitor output buffer knob",
        "Drag up or down to change the monitor buffer. Release to apply. Double-click for Automatic.",
        0,
        true,
    );
    if let Some((value, _)) = dial.change {
        *draft = Some(value);
    }
    if !ui.input(|i| i.pointer.any_down())
        && let Some(value) = draft.take()
    {
        *current = selection(value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dial_stops_match_every_menu_choice() {
        for value in std::iter::once(None).chain(SIZES.map(Some)) {
            assert_eq!(selection(position(value)), value);
        }
        assert_eq!(selection(127), Some(8192));
    }
}
