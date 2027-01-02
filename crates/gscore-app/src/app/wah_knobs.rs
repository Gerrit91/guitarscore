//! A wah block's knobs in the Sound chain window: what moves its pedal, and the knobs that
//! say something in that mode.

use gscore_guitar::{WahKnobs, knob_ranges};
use gscore_model::{Song, TrackIndex};
use gscore_sound_state::labels as knobs;

use super::string_sound::round_knob;
use crate::GuitarScoreApp;
use crate::chain_settings::{BlockChoice, BlockSetting, WahModeSetting, WahSetting};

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

/// A wah's knobs; whether anything changed. `signs`: its chain is a track's, whose wah signs
/// it can follow.
pub(super) fn wah_knobs(
    ui: &mut egui::Ui,
    block: &mut BlockSetting,
    all_wet: bool,
    signs: bool,
) -> bool {
    let defaults = WahKnobs::default();
    let mut wah = block.wah.unwrap_or_default();
    let mut changed = false;
    let items = WahModeSetting::ALL.map(|mode| {
        let works = signs || mode != WahModeSetting::Signs;
        let tip = if works {
            tip(mode)
        } else {
            "The wah signs stand on a track: only a wah in a track's own chain follows them"
        };
        (mode.label(), mode.label(), tip, works)
    });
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

impl GuitarScoreApp {
    /// A new block for the chain of `track`: a wah follows the track's wah signs if it has
    /// any, else it rocks with the tempo.
    pub(super) fn new_block(&self, track: usize, choice: BlockChoice) -> BlockSetting {
        let mut block = BlockSetting::of(choice);
        let song = self.tabs.get(self.active).map(|tab| tab.document.song());
        if choice == BlockChoice::Wah && song.is_some_and(|song| has_wah_signs(song, track)) {
            block.wah = Some(WahSetting {
                mode: WahModeSetting::Signs,
                ..WahSetting::default()
            });
        }
        block
    }
}

/// Whether the score has a wah sign on `track`.
fn has_wah_signs(song: &Song, track: usize) -> bool {
    let Some(track) = song.track(TrackIndex::new(track)) else {
        return false;
    };
    track
        .all_staves()
        .flat_map(|staff| staff.measures())
        .flat_map(|measure| measure.voices())
        .flat_map(|voice| voice.beats())
        .any(|beat| beat.wah().is_some())
}

#[cfg(test)]
mod tests {
    use gscore_model::testing::{TestNote, song_with_notes_on_tracks};
    use gscore_model::{BeatEffect, BeatIndex, BeatPosition, MeasureIndex, StaffIndex};
    use gscore_model::{VoiceIndex, Wah};

    use super::*;

    #[test]
    fn a_new_wah_looks_for_signs_on_its_own_track() {
        let mut song = song_with_notes_on_tracks(2, &[(1, &[TestNote::new(3, 2)])]).unwrap();
        assert!(!has_wah_signs(&song, 1));
        let at = BeatPosition {
            track: TrackIndex::new(1),
            staff: StaffIndex::new(0),
            measure: MeasureIndex::new(0),
            voice: VoiceIndex::new(0),
            beat: BeatIndex::new(0),
        };
        let _ = song
            .set_beat_effect(at, BeatEffect::Wah(Some(Wah::Open)))
            .unwrap();
        assert!(has_wah_signs(&song, 1));
        assert!(!has_wah_signs(&song, 0) && !has_wah_signs(&song, 9));
    }
}
