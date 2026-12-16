//! The merge view's chosen-bar preview: the merged bar in compact tablature, with the
//! conflicted beats or the whole bar highlighted in red/orange.

use egui::{Color32, RichText, ScrollArea, Sense, Stroke, vec2};
use gscore_layout::{Fonts, LayoutOptions, MusicFontChoice, Theme};
use gscore_model::{
    BeatIndex, MeasureIndex, Song, SongTextField, TrackIndex, TrackStaves, VoiceIndex,
};

use super::super::style;
use super::{MergeAction, MergeTab};
use crate::canvas::{self, Arrangement, POINTS_PER_SPACE, Surface};

const CONFLICT: Color32 = Color32::from_rgb(0xE8, 0x54, 0x3D);

pub(super) fn show(
    ui: &mut egui::Ui,
    merge: &MergeTab,
    song: &Song,
    fonts: Option<&Fonts>,
    palette: &Theme,
    music: MusicFontChoice,
    actions: &mut Vec<MergeAction>,
) {
    let measures = song.measure_count();
    let tracks = song.track_count();
    let bar = if measures > 0 {
        merge.selected_bar.min(measures.saturating_sub(1))
    } else {
        0
    };
    let track = if tracks > 0 {
        merge.selected_track.min(tracks.saturating_sub(1))
    } else {
        0
    };
    let name = song
        .track(TrackIndex::new(track))
        .map_or_else(|| "No track".to_owned(), |view| view.name().to_owned());
    let bar_conflicts: Vec<_> = merge
        .conflicts
        .iter()
        .enumerate()
        .filter(|(_, conflict)| conflict.bar == Some(bar))
        .collect();
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(16, 8))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "Bar {}  Track {}: {name}",
                            bar.saturating_add(1),
                            track.saturating_add(1)
                        ))
                        .size(17.0)
                        .strong(),
                    );
                    ui.add_space(8.0);
                    if ui
                        .add_enabled(!bar_conflicts.is_empty(), egui::Button::new("Take my bar"))
                        .on_hover_text("Resolve every conflict in this bar to mine")
                        .clicked()
                    {
                        actions.push(MergeAction::TakeMyBar);
                    }
                });
                if bar_conflicts.is_empty() {
                    ui.label(RichText::new("No conflicts in this bar.").weak());
                } else {
                    ui.label(
                        RichText::new(format!(
                            "{} conflict(s) in this bar (choose Mine or Theirs on the right)",
                            bar_conflicts.len()
                        ))
                        .color(CONFLICT),
                    );
                }
                ui.add_space(6.0);
                let Some(fonts) = fonts else {
                    ui.label("The music font could not be loaded.");
                    return;
                };
                let width = ui.available_width().max(80.0);
                let layout = match single_bar_layout(song, track, bar, fonts, width) {
                    Ok(layout) => layout,
                    Err(error) => {
                        ui.label(format!("The bar could not be drawn: {error}"));
                        return;
                    }
                };
                let scale = POINTS_PER_SPACE;
                let top_units = layout
                    .places
                    .systems
                    .first()
                    .map_or(0.0, |system| (system.top - 2.5).max(0.0));
                let height = ((layout.height - top_units).max(5.0) * scale + 8.0).max(60.0);
                let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                ui.ctx().accesskit_node_builder(response.id, |node| {
                    node.set_label("Merge bar preview");
                    node.set_role(egui::Role::Image);
                });
                let painter = ui.painter_at(rect);
                let paper = canvas::color(palette.paper);
                let tokens = style::tokens(ui);
                painter.rect_filled(rect, 4.0, paper);
                painter.rect_stroke(
                    rect,
                    4.0,
                    Stroke::new(1.0, tokens.line),
                    egui::StrokeKind::Inside,
                );
                let inner = rect.shrink(4.0);
                let origin = egui::pos2(inner.left(), inner.top() - top_units * scale);
                let clip = painter.with_clip_rect(inner);
                let arrangement = Arrangement::new(&layout, 1);
                canvas::paint(
                    &clip,
                    origin,
                    &layout,
                    &arrangement,
                    palette,
                    1.0,
                    inner,
                    Surface::Screen,
                    music,
                );
                let to_screen = |r: gscore_layout::Rect| {
                    egui::Rect::from_min_size(
                        egui::pos2(origin.x + r.origin.x * scale, origin.y + r.origin.y * scale),
                        vec2(r.width * scale, r.height * scale),
                    )
                };
                for (_, conflict) in &bar_conflicts {
                    if conflict.track.is_some_and(|row| row != track) {
                        continue;
                    }
                    let conflict_rect = match (conflict.voice, conflict.beat) {
                        (Some(voice), Some(beat)) => layout.places.column_rect(
                            MeasureIndex::new(0),
                            VoiceIndex::new(voice),
                            BeatIndex::new(beat),
                        ),
                        _ => layout.places.measure_rect(MeasureIndex::new(0)),
                    };
                    if let Some(conflict_rect) = conflict_rect {
                        let r = to_screen(conflict_rect);
                        clip.rect_filled(r, 2.0, CONFLICT.gamma_multiply(0.22));
                        clip.rect_stroke(
                            r,
                            2.0,
                            Stroke::new(1.8, CONFLICT),
                            egui::StrokeKind::Inside,
                        );
                    }
                }
                // List the conflicts in this bar under the preview.
                for (index, conflict) in bar_conflicts {
                    ui.label(
                        RichText::new(format!(
                            "\u{2022} [{}] {} — {}",
                            index.saturating_add(1),
                            conflict.location,
                            conflict.detail
                        ))
                        .weak(),
                    );
                }
            });
    });
}

fn single_bar_layout(
    song: &Song,
    track: usize,
    measure: usize,
    fonts: &Fonts,
    width: f32,
) -> Result<gscore_layout::Layout, String> {
    let count = song.measure_count();
    if measure >= count || track >= song.track_count() {
        return Err("the bar or track is not in this version".to_owned());
    }
    let mut copy = song.clone();
    while copy.measure_count() > measure.saturating_add(1) {
        let last = copy.measure_count().saturating_sub(1);
        let _ = copy
            .delete_measure(MeasureIndex::new(last))
            .map_err(|error| error.to_string())?;
    }
    for _ in 0..measure {
        let _ = copy
            .delete_measure(MeasureIndex::new(0))
            .map_err(|error| error.to_string())?;
    }
    for field in [
        SongTextField::Title,
        SongTextField::Subtitle,
        SongTextField::Artist,
        SongTextField::Album,
        SongTextField::Copyright,
    ] {
        let _ = copy.set_text(field, "");
    }
    let width = if width.is_finite() {
        width.round().clamp(120.0, 2400.0)
    } else {
        600.0
    };
    let width_units = (width / POINTS_PER_SPACE).max(40.0);
    let options = LayoutOptions {
        page_width: width_units,
        margin_left: 1.0,
        margin_right: 1.0,
        margin_top: 1.0,
        margin_bottom: 1.0,
        page_numbers: false,
        copyright: false,
        running_header: false,
        multi_bar_rests: false,
        ignore_bars_per_system: true,
        notation: true,
        track_staves: vec![(TrackIndex::new(track), TrackStaves::TAB_ONLY)],
        ..LayoutOptions::default()
    };
    gscore_layout::layout_track(&copy, TrackIndex::new(track), &options, fonts)
        .map_err(|error| error.to_string())
}
