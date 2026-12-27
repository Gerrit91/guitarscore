//! Bars whose beats do not add up to their time signature (`Command::FixBars`).

use gscore_model::{Song, WrongBar};

use crate::selection::Selection;

/// The bars of `range` that are too short or too long, voice by voice. A beat selection
/// takes the bars it touches, in its own voice.
pub fn wrong_bars(song: &Song, range: Selection) -> Vec<WrongBar> {
    let bars = range.first_measure()..=range.last_measure();
    let mut wrong = song.wrong_bars();
    wrong.retain(|bar| {
        let at = bar.at;
        bars.contains(&at.measure)
            && match range {
                Selection::Beats {
                    track,
                    staff,
                    voice,
                    ..
                } => (at.track, at.staff, at.voice) == (track, staff, voice),
                Selection::Measures { track, .. } => track.is_none_or(|track| at.track == track),
            }
    });
    wrong
}
