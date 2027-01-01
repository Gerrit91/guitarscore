//! The drawer's Sections page: the song's sections as rows a finger can hit, each with its
//! color, its name and its bars. A tap selects the section's bars in every track and puts
//! the cursor at its start, as a click in the Song panel's list does: play then starts
//! there and the Loop tile loops it; while playing, playback jumps there.

use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, vec2};
use gscore_model::{MeasureIndex, Song};

use super::TARGET;
use crate::app::GuitarScoreApp;
use crate::app::style;
use crate::state::MeasureSelection;

/// How many rows the page shows before it scrolls.
const VISIBLE_ROWS: f32 = 6.0;

/// One section of the song: its first and last bar (0-based), its name and its color.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct SongSection {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) title: String,
    pub(super) color: Color32,
}

/// The song's sections in order: each lasts from its bar to the bar before the next one,
/// or to the song's last bar (as the Song panel lists them).
pub(super) fn song_sections(song: &Song) -> Vec<SongSection> {
    let count = song.measure_count();
    let starts: Vec<(usize, gscore_model::Section)> = (0..count)
        .filter_map(|measure| {
            song.section(MeasureIndex::new(measure))
                .map(|section| (measure, section))
        })
        .collect();
    starts
        .iter()
        .enumerate()
        .map(|(index, (start, section))| {
            let next = starts
                .get(index.saturating_add(1))
                .map_or(count, |(next, _)| *next);
            let (red, green, blue) = section.color.parts();
            SongSection {
                start: *start,
                end: next.saturating_sub(1).max(*start),
                title: if section.title.trim().is_empty() {
                    "(untitled section)".to_owned()
                } else {
                    section.title.clone()
                },
                color: Color32::from_rgb(red, green, blue),
            }
        })
        .collect()
}

impl GuitarScoreApp {
    /// The Sections page's rows; returns whether one was tapped (and went there).
    pub(super) fn practice_sections(&mut self, ui: &mut egui::Ui) -> bool {
        let Some(tab) = self.tabs.get(self.active) else {
            return false;
        };
        let sections = song_sections(tab.document.song());
        let cursor = tab.document.editor().cursor().measure.get();
        let track = tab.track;
        let mut chosen = None;
        let list = egui::ScrollArea::vertical()
            .max_height(VISIBLE_ROWS * TARGET)
            .auto_shrink([false, true]);
        super::rows::panel(ui, 6.0, |ui| {
            list.show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for section in &sections {
                    let here = (section.start..=section.end).contains(&cursor);
                    if section_row(ui, section, here).clicked() {
                        chosen = Some((section.start, section.end));
                    }
                }
            });
        });
        let Some((start, end)) = chosen else {
            return false;
        };
        self.select_measures(MeasureSelection::new(start).to(end));
        self.move_cursor_to(track, start);
        true
    }
}

/// One section's row: its color, its name, its bars on the right; marked while the cursor
/// is in it.
fn section_row(ui: &mut egui::Ui, section: &SongSection, here: bool) -> egui::Response {
    let (row, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), TARGET), Sense::click());
    let (first, last) = (
        section.start.saturating_add(1),
        section.end.saturating_add(1),
    );
    let bars = if first == last {
        format!("bar {first}")
    } else {
        format!("bars {first}–{last}")
    };
    let label = section.title.clone();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    let tokens = style::tokens(ui);
    let painter = ui.painter();
    if here {
        painter.rect_filled(row.shrink2(vec2(0.0, 2.0)), 10.0, tokens.control_active);
    } else if response.hovered() || response.is_pointer_button_down_on() {
        painter.rect_filled(row.shrink2(vec2(0.0, 2.0)), 10.0, tokens.control_hover);
    }
    let swatch = Rect::from_center_size(
        Pos2::new(row.left() + 14.0, row.center().y),
        vec2(6.0, 24.0),
    );
    painter.rect_filled(swatch, 3.0, section.color);
    let bars_width = 96.0;
    painter.text(
        Pos2::new(row.right() - 10.0, row.center().y),
        Align2::RIGHT_CENTER,
        bars,
        FontId::proportional(13.0),
        tokens.text_weak,
    );
    painter
        .with_clip_rect(Rect::from_min_max(
            row.min,
            Pos2::new(row.right() - bars_width, row.bottom()),
        ))
        .text(
            Pos2::new(swatch.right() + 12.0, row.center().y),
            Align2::LEFT_CENTER,
            &section.title,
            FontId::proportional(15.0),
            tokens.text,
        );
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_section_lasts_until_the_next_one_or_the_songs_end() {
        let mut song =
            gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 6).expect("a song");
        assert!(song_sections(&song).is_empty());
        for (measure, title) in [(0, "Intro"), (2, "Verse"), (5, "Outro")] {
            let _ = song
                .set_section(
                    MeasureIndex::new(measure),
                    title,
                    gscore_model::Section::DEFAULT_COLOR,
                )
                .expect("set");
        }
        let spans: Vec<(usize, usize, String)> = song_sections(&song)
            .into_iter()
            .map(|section| (section.start, section.end, section.title))
            .collect();
        assert_eq!(
            spans,
            [
                (0, 1, "Intro".to_owned()),
                (2, 4, "Verse".to_owned()),
                (5, 5, "Outro".to_owned()),
            ]
        );
    }
}
