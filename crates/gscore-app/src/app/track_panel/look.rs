//! How the track looks: its color (a palette of presets, or any color), and which staves
//! its page shows.

use gscore_edit::Command;
use gscore_model::{TrackIndex, TrackStaves};

use super::TrackPanel;
use crate::app::tiles::{self, Face};
use crate::app::{style, swatches};

/// The track color: one click on a preset, or the color picker for any other.
pub(super) fn color(
    ui: &mut egui::Ui,
    index: usize,
    snapshot: &TrackPanel,
    commands: &mut Vec<(Command, bool)>,
) -> bool {
    let track = TrackIndex::new(index);
    ui.label(egui::RichText::new("Color").color(style::tokens(ui).text_weak));
    let mut color = snapshot.color;
    let chosen = swatches::chooser(ui, &mut color);
    if let Some(chosen) = chosen {
        let merge = swatches::goes_on(ui, chosen);
        commands.push((Command::SetTrackColor { track, color }, merge));
    }
    chosen == Some(swatches::Chosen::Preset)
}

/// The tile of standard notation: a treble clef.
pub(in crate::app) const NOTATION_FACE: Face<'static> = Face::Glyph {
    text: "\u{E050}",
    size: 17.0,
    baseline: 4.0,
};
/// The tile of tablature: the tab clef.
pub(in crate::app) const TABLATURE_FACE: Face<'static> = Face::Glyph {
    text: "\u{E06D}",
    size: 17.0,
    baseline: 0.0,
};
/// The tile of a drum kit's percussion staff: the percussion clef.
const PERCUSSION_FACE: Face<'static> = Face::Glyph {
    text: "\u{E069}",
    size: 17.0,
    baseline: 0.0,
};
/// The tile of slash notation: a rhythm slash, as the slash staff writes a beat.
pub(in crate::app) const SLASH_FACE: Face<'static> = Face::Glyph {
    text: "\u{E101}",
    size: 34.0,
    baseline: 0.0,
};

/// Why a track without pitches has no standard notation.
const NO_PITCHES: &str = "This track has no tuning to write notes from";

/// What the staff switches of a track start from.
#[derive(Debug, Clone, Copy)]
pub(in crate::app) struct StaffChoice {
    pub(in crate::app) staves: TrackStaves,
    pub(in crate::app) percussion: bool,
    /// Whether notation can be written: it needs pitches (a tuning, or a voice's stand-in
    /// strings); slash notation does not.
    pub(in crate::app) has_pitches: bool,
    /// Whether the track is on a grand staff; each of its two staves shows the chosen kinds.
    pub(in crate::app) grand: bool,
    /// Why it has no tablature, if it cannot be chosen here.
    pub(in crate::app) no_tab: Option<&'static str>,
}

/// The choice between a single staff and a grand staff, beside the [`staff_tiles`], in every
/// track; greyed out for drums and without standard notation. Returns whether another one was chosen, and which.
pub(in crate::app) fn grand_staff_tiles(
    ui: &mut egui::Ui,
    choice: StaffChoice,
    of: &str,
) -> Option<bool> {
    ui.add_space(8.0);
    let two = "Grand staff\nTwo staves: notes below middle C move to the lower one";
    // One that has two staves can always go back.
    let missing = if choice.grand {
        None
    } else if choice.percussion {
        Some("A drum kit has a single staff")
    } else if !choice.staves.notation() {
        Some("Only with standard notation")
    } else {
        None
    };
    let one = "Single staff\nNotes of a lower staff join the upper ones, in a voice of their own \
               where the rhythms differ";
    let mut chosen = None;
    for (grand, face, name, tip) in [
        (false, Face::SingleStaff, "Single staff", one),
        (true, Face::GrandStaff, "Grand staff", two),
    ] {
        let on = choice.grand == grand;
        let label = format!("{name}{of}");
        let tip = missing.map_or_else(|| tip.to_owned(), |why| format!("{tip}\n{why}"));
        if tiles::tile(
            ui,
            face,
            on && missing.is_none(),
            missing.is_none(),
            &label,
            &tip,
        )
        .clicked()
            && !on
        {
            chosen = Some(grand);
        }
    }
    chosen
}

/// How a tile is drawn, see [`tiles::tile`].
type DrawTile = fn(&mut egui::Ui, Face<'_>, bool, bool, &str, &str) -> egui::Response;

/// Three independent switches — standard notation, tablature and slash notation — with at
/// least one always on. `of` says whose they are, where there are several (" of ..."). Returns
/// the new choice.
pub(in crate::app) fn staff_tiles(
    ui: &mut egui::Ui,
    tile: DrawTile,
    choice: StaffChoice,
    of: &str,
) -> Option<TrackStaves> {
    let staves = choice.staves;
    ui.spacing_mut().item_spacing.x = 2.0;
    // A drum kit is always written on a percussion staff (its tile is on and fixed); its
    // one choice is the drum tab below it, which shows each hit's MIDI drum note.
    if choice.percussion {
        let on = staves.tablature();
        tile(
            ui,
            PERCUSSION_FACE,
            true,
            false,
            &format!("Percussion staff{of}"),
            "The percussion staff\nA drum kit is always written on it",
        );
        let response = tile(
            ui,
            TABLATURE_FACE,
            on,
            true,
            &format!("Drum tablature{of}"),
            "Show a tablature below the percussion staff: each hit's MIDI drum note on the line \
             of the kit it is stored on",
        );
        // The percussion staff always shows, so the notation switch stays on with the tab off
        // (a track must keep one staff).
        let next = if on {
            TrackStaves::NOTATION_ONLY
        } else {
            staves.with_tablature(true)
        };
        return (response.clicked() && next != staves).then_some(next);
    }
    let count = staves.count();
    let mut chosen = None;
    for (staff, face, label, tip, on, possible) in [
        (
            Staff::Notation,
            NOTATION_FACE,
            "Standard notation",
            "Show standard notation",
            staves.notation(),
            choice.has_pitches,
        ),
        (
            Staff::Tablature,
            TABLATURE_FACE,
            "Tablature",
            "Show the tablature",
            staves.tablature(),
            choice.no_tab.is_none(),
        ),
        (
            Staff::Slash,
            SLASH_FACE,
            "Slash notation",
            "Show rhythm slashes instead of pitches",
            staves.slash(),
            true,
        ),
    ] {
        let last_one = on && count == 1;
        let enabled = possible && !last_one;
        let tip = if last_one {
            format!("{tip}\nAt least one staff must stay on")
        } else if !possible {
            let why = choice.no_tab.filter(|_| matches!(staff, Staff::Tablature));
            format!("{tip}\n{}", why.unwrap_or(NO_PITCHES))
        } else {
            tip.to_owned()
        };
        let response = tile(ui, face, on, enabled, &format!("{label}{of}"), &tip);
        if response.clicked() && enabled {
            let next = match staff {
                Staff::Notation => staves.with_notation(!on),
                Staff::Tablature => staves.with_tablature(!on),
                Staff::Slash => staves.with_slash(!on),
            };
            chosen = (next != staves).then_some(next);
        }
    }
    chosen
}

/// The track's staves (see [`staff_tiles`]). Returns whether the track's properties are asked
/// for.
pub(super) fn staves(
    ui: &mut egui::Ui,
    index: usize,
    snapshot: &TrackPanel,
    commands: &mut Vec<(Command, bool)>,
) -> bool {
    let mut properties = false;
    ui.add_space(4.0);
    let staves = snapshot.staves;
    let choice = StaffChoice {
        staves,
        percussion: snapshot.percussion,
        has_pitches: snapshot.has_pitches,
        grand: snapshot.grand,
        no_tab: None,
    };
    ui.horizontal(|ui| {
        if let Some(staves) = staff_tiles(ui, tiles::tile, choice, "") {
            let track = TrackIndex::new(index);
            commands.push((Command::SetTrackStaves { track, staves }, false));
        }
        if let Some(on) = grand_staff_tiles(ui, choice, "") {
            let track = TrackIndex::new(index);
            commands.push((Command::SetGrandStaff { track, on }, false));
        }
        if snapshot.percussion {
            return;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // Only where the staff shows other notes than the ones that sound.
            if let Some(written) = snapshot.written.filter(|_| staves.notation())
                && written.transposes()
            {
                let button = ui.button(written.name()).on_hover_text(
                    "Written pitch\nThe instrument reads other notes than the ones that sound. \
                     Click to change it.",
                );
                ui.ctx().accesskit_node_builder(button.id, |node| {
                    node.set_label("Written pitch");
                });
                properties = button.clicked();
            }
        });
    });
    properties
}

/// The three staves a track can show.
#[derive(Debug, Clone, Copy)]
enum Staff {
    Notation,
    Tablature,
    Slash,
}
