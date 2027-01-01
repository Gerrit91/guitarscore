//! The practice view's mixer, a page of the drawer: one row per track, a finger's height,
//! with only what a rehearsal needs: the track's colour and name, its volume, mute and solo;
//! then the click (its volume, and M switching it off) and the master's volume. Pan, the
//! sends, the meters and the sound chain stay in the full interface's mixer; the shown
//! track's sound is the drawer's Sound row.

use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, vec2};
use gscore_edit::Command;
use gscore_model::{MASTER_UNITY, TrackIndex};

use super::TARGET;
use crate::app::GuitarScoreApp;
use crate::app::grid;
use crate::app::grid::mixer::{TRACK_UNITY, db_text};
use crate::app::style;

/// The gap between two rows.
const ROW_GAP: f32 = 4.0;
/// The room for a row's name.
const NAME_WIDTH: f32 = 96.0;
/// What a row is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A track, by its index.
    Track(usize),
    /// The metronome's click.
    Click,
    /// The master, over every track.
    Master,
}

/// One row as it is drawn.
struct Row {
    kind: Kind,
    name: String,
    performer: String,
    color: Color32,
    /// 0-127.
    volume: u8,
    /// Its volume as text under the slider.
    level: String,
    /// Its mute, if it has one (for the click: whether it is off).
    muted: Option<bool>,
    soloed: Option<bool>,
}

/// What a row asked for this frame.
#[derive(Default)]
struct Asked {
    /// A new volume, and whether it continues the drag before it (one undo step).
    volume: Option<(u8, bool)>,
    mute: bool,
    solo: bool,
}

/// How tall `rows` rows are together.
fn rows_height(rows: usize) -> f32 {
    rows as f32 * (TARGET + ROW_GAP) - ROW_GAP.min(rows as f32 * ROW_GAP)
}

/// The click's volume (0 to 1) as a slider value (0-127), and back.
fn click_value(volume: f32) -> u8 {
    (volume.clamp(0.0, 1.0) * 127.0).round() as u8
}

fn click_volume(value: u8) -> f32 {
    f32::from(value) / 127.0
}

impl GuitarScoreApp {
    /// The mixer's rows, scrolling when `most` is too low for them all.
    pub(super) fn practice_mixer(&mut self, ui: &mut egui::Ui, most: f32) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let song = tab.document.song();
        let sound = tab.sound();
        let automated = self.playback.automated_mix(song);
        let tokens = style::tokens(ui);
        let mut rows: Vec<Row> = song
            .tracks()
            .map(|track| {
                let (red, green, blue) = track.color().parts();
                // While the song plays, the slider moves with the track's volume changes.
                let volume = automated
                    .tracks
                    .get(track.index().get())
                    .and_then(|mix| mix.volume)
                    .or_else(|| song.track_sound(track.index()).map(|sound| sound.volume))
                    .unwrap_or(104);
                Row {
                    kind: Kind::Track(track.index().get()),
                    name: track.name().to_owned(),
                    performer: sound.performer(track.index().get()).to_owned(),
                    color: Color32::from_rgb(red, green, blue),
                    volume,
                    level: db_text(volume, TRACK_UNITY),
                    muted: Some(track.is_muted()),
                    soloed: Some(track.is_soloed()),
                }
            })
            .collect();
        let click = click_value(self.playback.metronome_volume());
        rows.push(Row {
            kind: Kind::Click,
            name: "Click".to_owned(),
            performer: String::new(),
            color: tokens.text_weak,
            volume: click,
            level: format!("{:.0} %", click_volume(click) * 100.0),
            muted: Some(!self.playback.metronome()),
            soloed: None,
        });
        let own = song.master_mix().volume;
        let master = automated.master.volume.unwrap_or(own);
        rows.push(Row {
            kind: Kind::Master,
            name: "Master".to_owned(),
            performer: String::new(),
            color: tokens.text,
            volume: master,
            level: db_text(master, MASTER_UNITY),
            muted: None,
            soloed: None,
        });
        // The card has a margin above and below.
        let high = (most - 12.0).min(rows_height(rows.len()));
        let mut asked = Vec::new();
        let list = egui::ScrollArea::vertical()
            .id_salt("practice_mixer")
            .max_height(high)
            .min_scrolled_height(high)
            .auto_shrink([false, true]);
        super::rows::panel(ui, 10.0, |ui| {
            list.show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = ROW_GAP;
                for (index, row) in rows.iter().enumerate() {
                    // Tracks may share a name: each row's widgets are told apart by its
                    // place.
                    let change = ui.push_id(("practice_mixer_row", index), |ui| mix_row(ui, row));
                    asked.push((row.kind, row.muted, row.soloed, change.inner));
                }
            });
        });
        for (kind, muted, soloed, asked) in asked {
            self.apply_mix_row(kind, muted, soloed, asked);
        }
    }

    /// Sets a volume, unless the slider follows its automation now.
    fn set_volume(&mut self, command: Command, merge: bool) {
        let automated = self
            .document()
            .map(|document| self.playback.automated_mix(document.song()));
        if grid::sets_automated(&command, &automated.unwrap_or_default()) {
            self.status = Some(grid::AUTOMATED_NOTICE.to_owned());
        } else {
            self.apply_command(command, merge);
        }
    }

    /// Does what a row asked for.
    fn apply_mix_row(
        &mut self,
        kind: Kind,
        muted: Option<bool>,
        soloed: Option<bool>,
        asked: Asked,
    ) {
        match kind {
            Kind::Track(index) => {
                let track = TrackIndex::new(index);
                if let Some((volume, merge)) = asked.volume {
                    self.set_volume(Command::SetTrackVolume { track, volume }, merge);
                }
                if asked.mute {
                    let mute = !muted.unwrap_or_default();
                    self.apply_command(Command::SetTrackMute { track, mute }, false);
                }
                if asked.solo {
                    let solo = !soloed.unwrap_or_default();
                    self.apply_command(Command::SetTrackSolo { track, solo }, false);
                }
            }
            Kind::Click => {
                if let Some((volume, _)) = asked.volume {
                    self.set_metronome_volume(click_volume(volume));
                }
                if asked.mute {
                    // Muted is off: unmuting switches the click on.
                    self.set_metronome(muted.unwrap_or_default());
                }
            }
            Kind::Master => {
                if let Some((volume, merge)) = asked.volume {
                    self.set_volume(Command::SetMasterVolume { volume }, merge);
                }
            }
        }
    }
}

/// One row: its colour and name, its volume across the room left, its mute and solo where
/// it has them.
fn mix_row(ui: &mut egui::Ui, row: &Row) -> Asked {
    let tokens = style::tokens(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), TARGET), Sense::hover());
    let mut asked = Asked::default();
    // The colour bar and the name.
    let bar = Rect::from_min_size(
        Pos2::new(rect.left(), rect.center().y - 8.0),
        vec2(5.0, 16.0),
    );
    ui.painter().rect_filled(bar, 1.0, row.color);
    let name = Rect::from_min_max(
        Pos2::new(bar.right() + 8.0, rect.top()),
        Pos2::new(rect.left() + NAME_WIDTH, rect.bottom()),
    );
    let font = if row.kind == Kind::Master {
        FontId::new(14.0, egui::FontFamily::Name(crate::fonts::BOLD.into()))
    } else {
        FontId::proportional(14.0)
    };
    crate::app::track_label::paint(ui, name, &row.name, &row.performer, font, tokens.text);
    // Mute and solo at the right end, a finger's size each; a row without them keeps
    // their room, so every slider is as long.
    let solo = Rect::from_min_size(
        Pos2::new(rect.right() - TARGET, rect.top()),
        vec2(TARGET, TARGET),
    );
    let mute = solo.translate(vec2(-(TARGET + 6.0), 0.0));
    if let Some(muted) = row.muted {
        let label = if row.kind == Kind::Click {
            "Mute the click".to_owned()
        } else {
            format!("Mute {}", row.name)
        };
        asked.mute = switch_button(
            ui,
            mute,
            "M",
            &label,
            muted.then_some((tokens.mute, Color32::WHITE)),
        )
        .clicked();
    }
    if let Some(soloed) = row.soloed {
        asked.solo = switch_button(
            ui,
            solo,
            "S",
            &format!("Solo {}", row.name),
            soloed.then_some((tokens.solo, Color32::from_rgb(0x23, 0x1A, 0x05))),
        )
        .clicked();
    }
    // The volume between the name and the buttons, its level written under the slider's
    // end.
    let room = Rect::from_min_max(
        Pos2::new(name.right() + 8.0, rect.top()),
        Pos2::new(mute.left() - 10.0, rect.bottom()),
    );
    if room.width() > TARGET {
        let mut volume = row.volume;
        let response = ui
            .scope_builder(egui::UiBuilder::new().max_rect(room), |ui| {
                ui.spacing_mut().slider_width = room.width();
                ui.spacing_mut().interact_size.y = TARGET;
                ui.add(
                    egui::Slider::new(&mut volume, 0..=127)
                        .show_value(false)
                        .trailing_fill(true),
                )
                .on_hover_text(format!("Volume {}", row.name))
            })
            .inner;
        ui.painter().text(
            Pos2::new(room.right(), rect.bottom() - 1.0),
            Align2::RIGHT_BOTTOM,
            &row.level,
            FontId::proportional(10.0),
            tokens.text_weak,
        );
        if response.changed() && volume != row.volume {
            asked.volume = Some((volume, response.dragged() && !response.drag_started()));
        }
    }
    asked
}

/// A square button a finger's size with `text`, filled with `on`'s colours while it is
/// on.
fn switch_button(
    ui: &mut egui::Ui,
    rect: Rect,
    text: &str,
    label: &str,
    on: Option<(Color32, Color32)>,
) -> egui::Response {
    let response = ui.interact(rect, ui.scope_id().with(label), Sense::click());
    let selected = on.is_some();
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label));
    let tokens = style::tokens(ui);
    let shape = rect.shrink(4.0);
    let (fill, ink) = on.unwrap_or((tokens.panel, tokens.text));
    ui.painter().rect_filled(shape, 6.0, fill);
    if on.is_none() {
        ui.painter().rect_stroke(
            shape,
            6.0,
            Stroke::new(1.0, tokens.line),
            egui::StrokeKind::Inside,
        );
    }
    ui.painter().text(
        shape.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::new(15.0, egui::FontFamily::Name(crate::fonts::BOLD.into())),
        ink,
    );
    response.on_hover_text(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rows_are_a_finger_tall_with_a_gap_between() {
        assert_eq!(rows_height(0), 0.0);
        assert_eq!(rows_height(1), TARGET);
        assert_eq!(rows_height(3), 3.0 * TARGET + 2.0 * ROW_GAP);
    }

    #[test]
    fn the_click_volume_goes_to_the_slider_and_back() {
        for value in [0_u8, 1, 64, 126, 127] {
            assert_eq!(click_value(click_volume(value)), value);
        }
        assert_eq!(click_value(2.0), 127);
    }
}
