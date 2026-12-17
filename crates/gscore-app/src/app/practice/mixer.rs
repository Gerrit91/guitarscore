//! The practice view's mixer on a small screen (narrower than [`super::NARROW`]): one row
//! per track, a finger's height, with only what a rehearsal needs: the track's colour and
//! name, its volume, mute and solo. Pan, the sends, the meters and the sound chain stay in
//! the full interface's mixer (a wider practice view shows that one); the shown track's
//! sound is the drawer's Sound tile.

use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, vec2};
use gscore_edit::Command;
use gscore_model::TrackIndex;

use super::TARGET;
use crate::app::GuitarScoreApp;
use crate::app::grid::mixer::{TRACK_UNITY, db_text};
use crate::app::style;

/// The gap between two rows.
const ROW_GAP: f32 = 4.0;
/// The room for a track's name.
const NAME_WIDTH: f32 = 96.0;

/// One track as a row shows it.
struct Row {
    name: String,
    color: Color32,
    volume: u8,
    muted: bool,
    soloed: bool,
}

/// How tall the rows of `tracks` tracks are together, without the panel's margins.
pub(super) fn rows_height(tracks: usize) -> f32 {
    tracks as f32 * (TARGET + ROW_GAP) - ROW_GAP.min(tracks as f32 * ROW_GAP)
}

impl GuitarScoreApp {
    /// The simple mixer's rows, scrolling when they do not all fit.
    pub(super) fn practice_simple_mixer(&mut self, ui: &mut egui::Ui) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let song = tab.document.song();
        let rows: Vec<Row> = song
            .tracks()
            .map(|track| {
                let (red, green, blue) = track.color().parts();
                Row {
                    name: track.name().to_owned(),
                    color: Color32::from_rgb(red, green, blue),
                    volume: song
                        .track_sound(track.index())
                        .map_or(104, |sound| sound.volume),
                    muted: track.is_muted(),
                    soloed: track.is_soloed(),
                }
            })
            .collect();
        let mut commands = Vec::new();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = ROW_GAP;
                for (index, row) in rows.iter().enumerate() {
                    // Tracks may share a name: each row's widgets are told apart by its
                    // place.
                    let change = ui.push_id(("practice_mixer_row", index), |ui| {
                        track_row(ui, index, row)
                    });
                    if let Some(command) = change.inner {
                        commands.push(command);
                    }
                }
            });
        for (command, merge) in commands {
            self.apply_command(command, merge);
        }
    }
}

/// One track's row: its colour and name, its volume across the room left, its mute and
/// solo. Returns the change asked for and whether it merges with the one before (a drag
/// of the volume is one undo step).
fn track_row(ui: &mut egui::Ui, index: usize, row: &Row) -> Option<(Command, bool)> {
    let tokens = style::tokens(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), TARGET), Sense::hover());
    let track = TrackIndex::new(index);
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
    ui.painter().with_clip_rect(name).text(
        Pos2::new(name.left(), rect.center().y),
        Align2::LEFT_CENTER,
        &row.name,
        FontId::proportional(14.0),
        tokens.text,
    );
    // Mute and solo at the right end, a finger's size each.
    let solo = Rect::from_min_size(
        Pos2::new(rect.right() - TARGET, rect.top()),
        vec2(TARGET, TARGET),
    );
    let mute = solo.translate(vec2(-(TARGET + 6.0), 0.0));
    let mut change = None;
    if switch_button(
        ui,
        mute,
        "M",
        &format!("Mute {}", row.name),
        row.muted.then_some((tokens.mute, Color32::WHITE)),
    )
    .clicked()
    {
        change = Some((
            Command::SetTrackMute {
                track,
                mute: !row.muted,
            },
            false,
        ));
    }
    if switch_button(
        ui,
        solo,
        "S",
        &format!("Solo {}", row.name),
        row.soloed
            .then_some((tokens.solo, Color32::from_rgb(0x23, 0x1A, 0x05))),
    )
    .clicked()
    {
        change = Some((
            Command::SetTrackSolo {
                track,
                solo: !row.soloed,
            },
            false,
        ));
    }
    // The volume between the name and the buttons, its gain written under the slider's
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
            db_text(volume, TRACK_UNITY),
            FontId::proportional(10.0),
            tokens.text_weak,
        );
        if response.changed() && volume != row.volume {
            change = Some((
                Command::SetTrackVolume { track, volume },
                response.dragged() && !response.drag_started(),
            ));
        }
    }
    change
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
}
