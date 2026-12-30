//! Tools › Track colors…: gives the ticked tracks the steps of a gradient, from the first to the
//! last; the others keep their color.
//! The track grid shows it while the window is open; OK makes it one undo step.

use egui::{Color32, Margin, Pos2, Rect, RichText, Sense, vec2};
use gscore_edit::Command;
use gscore_model::{TrackColor, TrackIndex};

use super::GuitarScoreApp;
use super::media::{ColorRow, MediaState, RowColors};
use super::shape_editor::Outcome;
use super::style;
use super::swatches;
use super::tab::TabId;
use super::table;

const WIDTH: f32 = 380.0;
/// The gradients offered.
const GRADIENTS: [(&str, &[u32]); 8] = [
    (
        "Rainbow",
        &[0xE5_3935, 0xFD_D835, 0x43_A047, 0x1E_88E5, 0x8E_24AA],
    ),
    ("Sunset", &[0xFF_D166, 0xF7_8C6B, 0xC2_407E, 0x5B_2A86]),
    ("Fire", &[0xFF_E082, 0xFB_8C00, 0xE5_3935, 0x8E_1B3A]),
    ("Forest", &[0xD4_E157, 0x66_BB6A, 0x2E_7D5B, 0x1F_4E5F]),
    ("Ocean", &[0xA8_E6CF, 0x2B_B3C0, 0x1E_6FB8, 0x2B_3A8C]),
    ("Ice", &[0xE0_F7FA, 0x81_D4FA, 0x5C_8FD6, 0x6A_5ACD]),
    ("Berry", &[0xF8_A5C2, 0xD8_1B60, 0x8E_24AA, 0x45_27A0]),
    ("Grey", &[0xD0_D0D0, 0x60_6060]),
];

/// A row that can have a color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    /// A track, by its place in the song.
    Track(usize),
    Other(ColorRow),
}

/// The open window.
#[derive(Debug)]
pub(super) struct TrackColorsWindow {
    tab: TabId,
    /// The gradient's colors, evenly apart; empty until one is chosen.
    stops: Vec<TrackColor>,
    /// Its ends, as the buttons show them.
    first: TrackColor,
    last: TrackColor,
    /// The rows in the grid's order, and whether each takes part.
    rows: Vec<(Row, bool)>,
    pos: Option<Pos2>,
}

/// A color as lightness and two opponent axes (Oklab), where a mix of two looks halfway.
fn to_lab(color: TrackColor) -> [f32; 3] {
    let (r, g, b) = color.parts();
    let [r, g, b, _] = egui::Rgba::from(Color32::from_rgb(r, g, b)).to_array();
    let l = 0.412_221_46_f32
        .mul_add(r, 0.536_332_55_f32.mul_add(g, 0.051_445_995 * b))
        .cbrt();
    let m = 0.211_903_5_f32
        .mul_add(r, 0.680_699_5_f32.mul_add(g, 0.107_396_96 * b))
        .cbrt();
    let s = 0.088_302_46_f32
        .mul_add(r, 0.281_718_85_f32.mul_add(g, 0.629_978_7 * b))
        .cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

fn from_lab([lightness, a, b]: [f32; 3]) -> TrackColor {
    let l = (lightness + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m = (lightness - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s = (lightness - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    let color = Color32::from(egui::Rgba::from_rgb(
        (4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s).clamp(0.0, 1.0),
        (-1.268_438 * l + 2.609_757_4 * m - 0.341_319_4 * s).clamp(0.0, 1.0),
        (-0.004_196_086 * l - 0.703_418_6 * m + 1.707_614_7 * s).clamp(0.0, 1.0),
    ));
    TrackColor::from_parts(color.r(), color.g(), color.b())
}

/// The color at `part` (0 to 1) of the gradient through `stops`.
fn color_at(stops: &[TrackColor], part: f32) -> TrackColor {
    let Some(last) = stops.len().checked_sub(1) else {
        return TrackColor::DEFAULT;
    };
    let place = part.clamp(0.0, 1.0) * last as f32;
    let index = (place as usize).min(last);
    let own = stops.get(index).copied().unwrap_or(TrackColor::DEFAULT);
    let rest = place - index as f32;
    let Some(next) = stops.get(index.saturating_add(1)).filter(|_| rest > 0.0) else {
        return own;
    };
    let (from, to) = (to_lab(own), to_lab(*next));
    let mut mixed = from;
    for (value, to) in mixed.iter_mut().zip(to) {
        *value += (to - *value) * rest;
    }
    from_lab(mixed)
}

/// `count` steps of the gradient, its two ends included.
fn steps(stops: &[TrackColor], count: usize) -> Vec<TrackColor> {
    let last = count.saturating_sub(1).max(1) as f32;
    (0..count)
        .map(|step| color_at(stops, step as f32 / last))
        .collect()
}

impl TrackColorsWindow {
    /// The rows of tab `tab` that get a color, each with it.
    fn colors(&self, tab: TabId) -> Vec<(Row, TrackColor)> {
        if self.tab != tab || self.stops.is_empty() {
            return Vec::new();
        }
        let ticked = self.rows.iter().filter(|(_, ticked)| *ticked);
        let steps = steps(&self.stops, ticked.clone().count());
        ticked.map(|(row, _)| *row).zip(steps).collect()
    }

    /// The tracks of tab `tab` that get a color, each with it.
    pub(super) fn track_colors(&self, tab: TabId) -> Vec<(usize, TrackColor)> {
        let colors = self.colors(tab).into_iter();
        let tracks = colors.filter_map(|(row, color)| match row {
            Row::Track(track) => Some((track, color)),
            Row::Other(_) => None,
        });
        tracks.collect()
    }

    fn choose(&mut self, stops: Vec<TrackColor>) {
        if let (Some(first), Some(last)) = (stops.first(), stops.last()) {
            (self.first, self.last) = (*first, *last);
        }
        self.stops = stops;
    }

    fn show(&mut self, ctx: &egui::Context, names: &[(String, Color32)]) -> Outcome {
        let mut outcome = Outcome::Open;
        let title = "Track colors";
        let size = vec2(WIDTH + 34.0, 430.0);
        let pos = *self
            .pos
            .get_or_insert_with(|| style::centered_window_pos(ctx, size));
        let popup = egui::Popup::is_any_open(ctx);
        egui::Window::new(title)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .current_pos(pos)
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                if style::window_title_bar(ui, title, &mut self.pos) {
                    outcome = Outcome::Cancel;
                }
                let escape = style::dialog_body(ui, Margin::symmetric(16, 12), |ui| {
                    ui.set_width(WIDTH);
                    self.gradients(ui);
                    ui.add_space(8.0);
                    self.ends(ui);
                    ui.add_space(8.0);
                    self.rows(ui, names);
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let ready =
                            !self.stops.is_empty() && self.rows.iter().any(|(_, ticked)| *ticked);
                        let ok = ui
                            .add_enabled(ready, egui::Button::new("OK"))
                            .on_disabled_hover_text("Choose a gradient and at least one track");
                        let enter = !popup && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if ok.clicked() || (enter && ready) {
                            outcome = Outcome::Apply;
                        }
                        if ui.button("Cancel").clicked() {
                            outcome = Outcome::Cancel;
                        }
                    });
                });
                if escape && !popup {
                    outcome = Outcome::Cancel;
                }
            });
        outcome
    }

    /// The rows with the colors they get (`names`: each one's name and color now); a click ticks
    /// one or leaves it out.
    fn rows(&mut self, ui: &mut egui::Ui, names: &[(String, Color32)]) {
        let colors = self.colors(self.tab);
        table::surface(ui, "track_colors", 8, |ui| {
            for ((name, own), (row, ticked)) in names.iter().zip(&mut self.rows) {
                let new = colors.iter().find(|(own, _)| own == row);
                let accessible = match row {
                    Row::Track(track) => format!("Color track {}: {name}", track.saturating_add(1)),
                    Row::Other(_) => format!("Color row: {name}"),
                };
                let look = table::Row {
                    label: name,
                    detail: None,
                    swatch: Some(new.map_or(*own, |(_, color)| swatches::color32(*color))),
                    symbol: None,
                    selected: false,
                    draggable: false,
                    accessible: &accessible,
                    hint: if *ticked {
                        "Click to keep its color"
                    } else {
                        "Keeps its color: click to include it"
                    },
                    reserve_right: 0.0,
                    check: Some(*ticked),
                };
                if table::row(ui, &look).1.clicked() {
                    *ticked = !*ticked;
                }
            }
        });
    }

    /// The gradients offered, two in a row.
    fn gradients(&mut self, ui: &mut egui::Ui) {
        egui::Grid::new("track_gradients")
            .num_columns(2)
            .spacing(vec2(12.0, 8.0))
            .show(ui, |ui| {
                for (index, (name, colors)) in GRADIENTS.iter().enumerate() {
                    let stops: Vec<TrackColor> =
                        colors.iter().map(|own| TrackColor::new(*own)).collect();
                    let reversed: Vec<TrackColor> = stops.iter().rev().copied().collect();
                    let chosen = self.stops == stops || self.stops == reversed;
                    let size = vec2((WIDTH - 12.0) / 2.0, 26.0);
                    let (rect, click) = ui.allocate_exact_size(size, Sense::click());
                    click.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::RadioButton, true, chosen, *name)
                    });
                    paint_gradient(ui, rect, &stops);
                    let tokens = style::tokens(ui);
                    if chosen || click.hovered() || click.has_focus() {
                        let color = if chosen {
                            tokens.accent
                        } else {
                            tokens.text_weak
                        };
                        let stroke = egui::Stroke::new(2.0, color);
                        let outside = egui::StrokeKind::Outside;
                        ui.painter()
                            .rect_stroke(rect.expand(1.0), 4.0, stroke, outside);
                    }
                    if click.on_hover_text(*name).clicked() {
                        self.choose(stops);
                    }
                    if index % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
    }

    /// The first and the last color, and the button that turns the gradient round.
    fn ends(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let size = vec2(34.0, 22.0);
            let mut ends = (self.first, self.last);
            ui.label(RichText::new("From").weak());
            swatches::color_button(ui, &mut ends.0, "First color", size);
            ui.add_space(6.0);
            ui.label(RichText::new("to").weak());
            swatches::color_button(ui, &mut ends.1, "Last color", size);
            // Ends of one's own make a gradient between the two.
            if ends != (self.first, self.last) {
                self.choose(vec![ends.0, ends.1]);
            }
            ui.add_space(6.0);
            let turn = ui
                .button("Turn round")
                .on_hover_text("The last track gets the first color");
            if turn.clicked() {
                let mut stops = if self.stops.is_empty() {
                    vec![self.first, self.last]
                } else {
                    self.stops.clone()
                };
                stops.reverse();
                self.choose(stops);
            }
        });
    }
}

/// The gradient through `stops` over `rect`, from left to right.
fn paint_gradient(ui: &egui::Ui, rect: Rect, stops: &[TrackColor]) {
    const PARTS: usize = 32;
    let mut mesh = egui::Mesh::default();
    for part in 0..=PARTS {
        let at = part as f32 / PARTS as f32;
        let color = swatches::color32(color_at(stops, at));
        let x = rect.left() + rect.width() * at;
        mesh.colored_vertex(egui::pos2(x, rect.top()), color);
        mesh.colored_vertex(egui::pos2(x, rect.bottom()), color);
        if part > 0 {
            let right = (part as u32).saturating_mul(2);
            let left = right.saturating_sub(2);
            mesh.add_triangle(left, left.saturating_add(1), right);
            mesh.add_triangle(left.saturating_add(1), right, right.saturating_add(1));
        }
    }
    ui.painter().add(mesh);
}

impl GuitarScoreApp {
    /// Opens the window for the active song.
    pub(super) fn open_track_colors(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let song = tab.document.song();
        let mut colors = song.tracks().map(|track| track.color());
        let first = colors.next().unwrap_or(TrackColor::DEFAULT);
        let last = colors.last().unwrap_or(first);
        let media = MediaState::of_song(song).unwrap_or_default();
        let mut rows: Vec<(Row, bool)> = (0..song.track_count())
            .map(|track| (Row::Track(track), true))
            .collect();
        // Not the song's tracks: they take part when they are ticked.
        let others = [
            (ColorRow::Audio, media.source.is_some()),
            (ColorRow::Video, media.has_video()),
            (ColorRow::Master, true),
        ];
        rows.extend(
            others
                .into_iter()
                .filter(|(_, there)| *there)
                .map(|(row, _)| (Row::Other(row), false)),
        );
        self.track_colors = Some(TrackColorsWindow {
            tab: tab.id,
            stops: Vec::new(),
            first,
            last,
            rows,
            pos: None,
        });
    }

    /// The colors of the audio, video and master rows of the active song, with those being
    /// chosen in the window.
    pub(super) fn row_colors(&self) -> RowColors {
        let Some(tab) = self.tabs.get(self.active) else {
            return RowColors::default();
        };
        let state = MediaState::of_song(tab.document.song());
        let mut colors = state.map(|state| state.colors).unwrap_or_default();
        if let Some(window) = &self.track_colors {
            for (row, color) in window.colors(tab.id) {
                if let Row::Other(row) = row {
                    colors.set(row, Some(color));
                }
            }
        }
        colors
    }

    /// The window, if it is open. It goes with its song.
    pub(super) fn show_track_colors(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self.track_colors.take() else {
            return;
        };
        let Some(tab) = self
            .tabs
            .get(self.active)
            .filter(|tab| tab.id == window.tab)
        else {
            return;
        };
        let song = tab.document.song();
        let mut media = MediaState::of_song(song).unwrap_or_default();
        let grey = ctx.global_style().visuals.weak_text_color();
        let names: Vec<(String, Color32)> = window
            .rows
            .iter()
            .map(|(row, _)| match row {
                Row::Track(track) => song.track(TrackIndex::new(*track)).map_or_else(
                    || (String::new(), grey),
                    |track| (track.name().to_owned(), swatches::color32(track.color())),
                ),
                Row::Other(row) => {
                    let name = match row {
                        ColorRow::Audio => "Audio",
                        ColorRow::Video => "Video",
                        ColorRow::Master => "Master",
                    };
                    let color = media.colors.get(*row);
                    (name.to_owned(), color.map_or(grey, swatches::color32))
                }
            })
            .collect();
        match window.show(ctx, &names) {
            Outcome::Apply => {
                let before = media.colors;
                let mut commands = Vec::new();
                for (row, color) in window.colors(window.tab) {
                    match row {
                        Row::Track(track) => {
                            let track = TrackIndex::new(track);
                            let own = song.track(track).map(|track| track.color());
                            if own.is_some_and(|own| own != color) {
                                commands.push(Command::SetTrackColor { track, color });
                            }
                        }
                        Row::Other(row) => media.colors.set(row, Some(color)),
                    }
                }
                if media.colors != before {
                    commands.push(Command::SetSongMedia {
                        state: Some(media.to_json()),
                    });
                }
                self.apply_commands(commands);
            }
            Outcome::Cancel => {}
            Outcome::Open | Outcome::Remove | Outcome::Listen => self.track_colors = Some(window),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing)]
    use super::*;

    #[test]
    fn the_steps_run_from_the_first_color_to_the_last() {
        for (name, colors) in GRADIENTS {
            let stops: Vec<TrackColor> = colors.iter().map(|own| TrackColor::new(*own)).collect();
            for count in [2, 3, 7] {
                let steps = steps(&stops, count);
                assert_eq!(steps.len(), count);
                assert_eq!(steps[0], stops[0], "{name}");
                assert_eq!(steps[count - 1], stops[stops.len() - 1], "{name}");
                assert!(steps.windows(2).all(|two| two[0] != two[1]), "{name}");
            }
        }
        let two = [TrackColor::new(0x11_2233), TrackColor::new(0xFF_FFFF)];
        assert_eq!(steps(&two, 1), [two[0]]);
        assert!(steps(&two, 0).is_empty());
    }

    #[test]
    fn a_color_comes_back_from_the_mixing_space() {
        for (_, rgb) in swatches::PRESETS {
            let color = TrackColor::new(rgb);
            let (a, b) = (color.parts(), from_lab(to_lab(color)).parts());
            let near = |a: u8, b: u8| a.abs_diff(b) <= 1;
            assert!(near(a.0, b.0) && near(a.1, b.1) && near(a.2, b.2));
        }
    }
}
