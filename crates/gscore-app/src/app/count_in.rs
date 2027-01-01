//! The choices of the count-in: how long it is, and in which time signature it counts. The
//! toolbar's menu, the settings and the practice view show the same ones.

use gscore_play::{CountInLength, has_half_bar};

use super::GuitarScoreApp;

/// What the switch for a count-in in 4/4 is called, and what it does.
pub(super) const FOUR_FOUR: &str = "Always in 4/4";
pub(super) const FOUR_FOUR_TIP: &str = "Count quarter notes in 4/4, whatever time signature the \
     song has there: for music in which everybody plays in another one";

/// "1/2 bar", "1 bar", "2 bars", ...
pub(super) fn length_label(length: CountInLength) -> String {
    match length {
        CountInLength::Half => "1/2 bar".to_owned(),
        CountInLength::Bars(1) => "1 bar".to_owned(),
        CountInLength::Bars(bars) => format!("{bars} bars"),
    }
}

impl GuitarScoreApp {
    /// Why half a bar cannot be counted in where the song would start now, if so.
    pub(super) fn no_half_count_in(&self) -> Option<String> {
        let tab = self.tabs.get(self.active)?;
        let cursor = tab.document.editor().cursor().position();
        let at = self.selection_start().unwrap_or(cursor);
        let kind = self.playback.count_in_kind();
        let signature = kind.signature(tab.document.song(), at).ok()?;
        (!has_half_bar(signature)).then(|| {
            format!(
                "A bar of {signature} has no half with whole beats: one bar is counted in. \
                 With “{FOUR_FOUR}” there is always a half"
            )
        })
    }

    /// The lengths to choose from, as the entries of a menu.
    pub(super) fn count_in_lengths(&mut self, ui: &mut egui::Ui) {
        let mut kind = self.playback.count_in_kind();
        let no_half = self.no_half_count_in();
        for length in CountInLength::all() {
            let why_not = no_half.as_ref().filter(|_| length == CountInLength::Half);
            let entry = egui::RadioButton::new(kind.length == length, length_label(length));
            let response = ui.add_enabled(why_not.is_none(), entry);
            let response = match why_not {
                Some(why_not) => response.on_disabled_hover_text(why_not),
                None => response,
            };
            if response.clicked() {
                kind.length = length;
                self.playback.set_count_in_kind(kind);
            }
        }
    }

    /// Counts in 4/4, or in the song's own time signature.
    pub(super) fn set_count_in_four_four(&mut self, on: bool) {
        let mut kind = self.playback.count_in_kind();
        kind.four_four = on;
        self.playback.set_count_in_kind(kind);
    }
}
