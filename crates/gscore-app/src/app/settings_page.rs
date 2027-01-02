//! The settings window's Page layout tab: paper size and orientation, margins, the score's
//! size, and what the header and footer show, with a preview of the first page. The song
//! takes each change once it is made (one undo step).

use std::sync::Arc;

#[cfg(not(target_arch = "wasm32"))]
use std::panic::{AssertUnwindSafe, catch_unwind};

use egui::{RichText, Sense, Ui};
use gscore_edit::Command;
use gscore_layout::{
    Fonts, Layout, LayoutCache, LayoutOptions, MusicFontChoice, NoteSpacing, Theme,
};
use gscore_model::{
    BarNumbers, LyricPlace, MAX_FIRST_INDENT_MM, MAX_LINE_SPACE, MAX_MARGIN_MM, PAGE_SIZE_MM,
    PageSetup, PaperSize, SCALE_RANGE, Song, TabRhythm, TrackIndex,
};

use super::page_lines::PageLines;
use crate::canvas::{self, Arrangement, POINTS_PER_SPACE};

/// The page setup being edited, and the song's when it was last synced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct PageDraft {
    pub(super) draft: PageSetup,
    pub(super) base: PageSetup,
}

impl PageDraft {
    pub(super) fn new(setup: PageSetup) -> Self {
        PageDraft {
            draft: setup,
            base: setup,
        }
    }

    /// Takes the song's page setup where it changed: by the draft itself, or by undo.
    pub(super) fn sync(&mut self, current: PageSetup) {
        if current != self.base {
            *self = PageDraft::new(current);
        }
    }

    /// The command that applies the draft, if it changed and is valid.
    pub(super) fn command(&self, current: PageSetup) -> Option<Command> {
        (self.draft != current && self.draft.check().is_ok())
            .then_some(Command::SetPageSetup { setup: self.draft })
    }
}

/// A labelled millimetre field.
fn millimetres(ui: &mut Ui, label: &str, value: &mut u16, range: (u16, u16)) {
    ui.label(label);
    let response = ui.add(
        egui::DragValue::new(value)
            .range(range.0..=range.1)
            .suffix(" mm"),
    );
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_label(label.to_owned()));
    ui.end_row();
}

/// The fields of the paper: size, orientation, margins, score size.
fn paper_fields(ui: &mut Ui, setup: &mut PageSetup) {
    egui::Grid::new("page_fields")
        .num_columns(2)
        .spacing([8.0, 4.0])
        .show(ui, |ui| {
            ui.label("Paper");
            let named = PaperSize::of(setup.width_mm, setup.height_mm);
            let landscape = setup.is_landscape();
            let paper = egui::ComboBox::from_id_salt("paper_size")
                .selected_text(named.map_or("Custom", PaperSize::name))
                .show_ui(ui, |ui| {
                    for size in PaperSize::ALL {
                        if ui
                            .selectable_label(named == Some(size), size.name())
                            .clicked()
                        {
                            let (width, height) = size.portrait_mm();
                            (setup.width_mm, setup.height_mm) = if landscape {
                                (height, width)
                            } else {
                                (width, height)
                            };
                        }
                    }
                });
            ui.ctx()
                .accesskit_node_builder(paper.response.id, |node| node.set_label("Paper size"));
            ui.end_row();
            ui.label("Orientation");
            ui.horizontal(|ui| {
                let tokens = super::style::tokens(ui);
                let portrait = super::style::choice_button(!landscape, "Portrait", tokens);
                if ui.add(portrait).clicked() && landscape {
                    *setup = setup.turned();
                }
                let turned = super::style::choice_button(landscape, "Landscape", tokens);
                if ui.add(turned).clicked() && !landscape {
                    *setup = setup.turned();
                }
            });
            ui.end_row();
            millimetres(ui, "Width", &mut setup.width_mm, PAGE_SIZE_MM);
            millimetres(ui, "Height", &mut setup.height_mm, PAGE_SIZE_MM);
            let margin = (0, MAX_MARGIN_MM);
            millimetres(ui, "Top margin", &mut setup.margins.top, margin);
            millimetres(ui, "Bottom margin", &mut setup.margins.bottom, margin);
            millimetres(ui, "Left margin", &mut setup.margins.left, margin);
            millimetres(ui, "Right margin", &mut setup.margins.right, margin);
            let indent = (0, MAX_FIRST_INDENT_MM);
            millimetres(
                ui,
                "First line's indent",
                &mut setup.first_indent_mm,
                indent,
            );
            ui.label("Space between lines");
            let response = ui.add(
                egui::DragValue::new(&mut setup.line_space_percent)
                    .range(0..=MAX_LINE_SPACE)
                    .suffix(" %"),
            );
            ui.ctx().accesskit_node_builder(response.id, |node| {
                node.set_label("Space between lines");
            });
            response.on_hover_text(
                "100 % is usual. A full page still spreads its lines down to the bottom.",
            );
            ui.end_row();
            ui.label("Score size");
            let response = ui.add(
                egui::DragValue::new(&mut setup.scale_percent)
                    .range(SCALE_RANGE.0..=SCALE_RANGE.1)
                    .suffix(" %"),
            );
            ui.ctx()
                .accesskit_node_builder(response.id, |node| node.set_label("Score size"));
            ui.end_row();
        });
}

/// The fields of what the score shows.
fn score_fields(ui: &mut Ui, setup: &mut PageSetup) {
    egui::Grid::new("score_fields")
        .num_columns(2)
        .spacing([8.0, 4.0])
        .show(ui, |ui| {
            ui.label("Bar numbers");
            ui.horizontal(|ui| {
                let tokens = super::style::tokens(ui);
                for (numbers, label) in [
                    (BarNumbers::All, "Every bar"),
                    (BarNumbers::EachLine, "Each line"),
                    (BarNumbers::None, "None"),
                ] {
                    let chosen = setup.bar_numbers == numbers;
                    let button = super::style::choice_button(chosen, label, tokens);
                    if ui.add(button).clicked() {
                        setup.bar_numbers = numbers;
                    }
                }
            });
            ui.end_row();
            ui.label("Lyrics");
            ui.horizontal(|ui| {
                let tokens = super::style::tokens(ui);
                for (place, label) in [
                    (LyricPlace::Below, "Below staff"),
                    (LyricPlace::Above, "Above staff"),
                    (LyricPlace::Hidden, "Hide"),
                ] {
                    let chosen = setup.lyrics == place;
                    let button = super::style::choice_button(chosen, label, tokens);
                    if ui.add(button).clicked() {
                        setup.lyrics = place;
                    }
                }
            });
            ui.end_row();
        });
    ui.add_space(6.0);
    ui.add(super::style::switch(
        &mut setup.tab_rhythm,
        "Tablature stems with standard notation",
    ))
    .on_hover_text(
        "Draws stems and beams under the tablature although standard notation shows the \
         rhythm too. Without standard or slash notation they are always there.",
    );
    tab_voices(ui, setup);
    ui.add(super::style::switch(
        &mut setup.chord_list,
        "Chord diagrams at the top of the score",
    ))
    .on_hover_text(
        "Lists the diagrams of the shown track once each, under its tuning. The ones over the \
         beats stay.",
    );
    ui.add(super::style::switch(
        &mut setup.diagrams,
        "Show chord diagrams with the chord names",
    ))
    .on_hover_text("Off shows the chords' names alone. A single chord's diagram is hidden in the chord window.");
    ui.add(super::style::switch(
        &mut setup.dynamics,
        "Dynamics in the score",
    ))
    .on_hover_text(
        "Writes ppp to fff where the loudness changes. They are played either way. Guitar Pro \
         hides them in its Rock and Jazz styles.",
    );
    ui.add(super::style::switch(
        &mut setup.slide_text,
        "“sl.” at legato slides",
    ));
    ui.add(super::style::switch(
        &mut setup.concert_tone,
        "Concert tone",
    ))
    .on_hover_text(CONCERT_TONE_TIP);
    ui.add(super::style::switch(
        &mut setup.standard_reading,
        "Read other tunings and capos as standard",
    ))
    .on_hover_text(STANDARD_READING_TIP);
}

/// Where the tablature has each voice's stems.
fn tab_voices(ui: &mut Ui, setup: &mut PageSetup) {
    ui.label("Tablature stems").on_hover_text(
        "Where the tablature writes each voice's stems and beams. With two voices on one side \
         only the first one that plays is written there.",
    );
    ui.indent("tab_voices", |ui| {
        egui::Grid::new("tab_voices_grid")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                for (voice, own) in (1..).zip(&mut setup.tab_voices) {
                    ui.label(format!("Voice {voice}"));
                    ui.horizontal(|ui| {
                        let tokens = super::style::tokens(ui);
                        for place in TabRhythm::ALL {
                            let label = match place {
                                TabRhythm::Above => "Above",
                                TabRhythm::Below => "Below",
                                TabRhythm::Hidden => "Hidden",
                            };
                            let button =
                                ui.add(super::style::choice_button(*own == place, label, tokens));
                            if button.clicked() {
                                *own = place;
                            }
                            ui.ctx().accesskit_node_builder(button.id, |node| {
                                node.set_label(format!("Voice {voice} {}", place.id()));
                            });
                        }
                    });
                    ui.end_row();
                }
            });
    });
}

/// What reading other tunings as standard does.
const STANDARD_READING_TIP: &str = "For a guitar or bass tuned up or down as a whole (Eb \
     standard, Drop C), or with a capo: standard notation shows the notes its frets have in \
     standard tuning, with the key to match. Off, it shows the notes that sound. The tablature \
     and the sound stay as they are.";

/// What concert tone does, wherever its switch stands.
pub(super) const CONCERT_TONE_TIP: &str = "Every staff shows the notes that sound, not the \
     ones written for a transposing instrument such as a Bb trumpet. A guitar stays an octave \
     up. Tablature and sound do not change.";

/// Width of the preview of the first page, in points.
const PREVIEW_WIDTH: f32 = 230.0;
/// The least width of the fields for the preview to stand beside them.
const FIELDS_WIDTH: f32 = 470.0;

/// The first page as the draft would print it, scaled to fit the preview's width.
fn preview_panel(ui: &mut Ui, layout: Option<&Layout>, valid: bool, music: MusicFontChoice) {
    ui.label(RichText::new("Preview").weak());
    let page = layout.and_then(|layout| layout.pages.first().map(|page| (layout, *page)));
    let Some((layout, _)) = page.filter(|_| valid) else {
        report_preview(None);
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(PREVIEW_WIDTH, PREVIEW_WIDTH * 297.0 / 210.0),
            Sense::hover(),
        );
        ui.painter()
            .rect_filled(rect, 2.0, ui.visuals().faint_bg_color);
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            if valid {
                "Open a song to see its pages"
            } else {
                "Fix the values to see the page"
            },
            egui::FontId::proportional(12.0),
            ui.visuals().weak_text_color(),
        );
        return;
    };
    paint_first_page(ui, layout, PREVIEW_WIDTH, music, "Page preview");
    report_preview(Some(layout));
    ui.label(
        RichText::new(format!("Page 1 of {}", layout.pages.len()))
            .small()
            .weak(),
    );
}

/// Paints the first page of `layout` on paper `width` points wide; `label` names it for
/// screen readers.
pub(in crate::app) fn paint_first_page(
    ui: &mut Ui,
    layout: &Layout,
    width: f32,
    music: MusicFontChoice,
    label: &str,
) {
    paint_page(ui, layout, 0, width, music, label, &[]);
}

/// Paints page `page` of `layout` (laid out on pages) `width` points wide, with a frame
/// in its colour around each of `marks` (in layout coordinates, staff spaces).
pub(in crate::app) fn paint_page(
    ui: &mut Ui,
    layout: &Layout,
    page: usize,
    width: f32,
    music: MusicFontChoice,
    label: &str,
    marks: &[(gscore_layout::Rect, egui::Color32)],
) {
    let Some(shown) = layout.pages.get(page) else {
        return;
    };
    let zoom = width / (shown.width * POINTS_PER_SPACE);
    let scale = POINTS_PER_SPACE * zoom;
    let height = shown.height * scale;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(label);
    });
    // The layout stacks its pages: shift the shown one up to the top.
    let origin = rect.min - egui::vec2(shown.origin.x, shown.origin.y) * scale;
    let painter = ui.painter_at(rect);
    canvas::paint(
        &painter,
        origin,
        layout,
        &Arrangement::new(layout, 1),
        &Theme::LIGHT,
        zoom,
        rect,
        canvas::Surface::Pages,
        music,
    );
    for (mark, color) in marks {
        let min = origin + egui::vec2(mark.origin.x, mark.origin.y) * scale;
        let area = egui::Rect::from_min_size(min, egui::vec2(mark.width, mark.height) * scale);
        painter.rect_filled(area, 2.0, color.gamma_multiply(0.15));
        painter.rect_stroke(
            area,
            2.0,
            egui::Stroke::new(2.0, *color),
            egui::StrokeKind::Outside,
        );
    }
}

/// Tells the browser's smoke test what the preview shows (its pages and the drawing
/// operations that are its ink); a no-op on the desktop.
fn report_preview(layout: Option<&Layout>) {
    #[cfg(target_arch = "wasm32")]
    {
        let pages = layout.map_or(0, |layout| layout.pages.len());
        let operations = layout.map_or(0, |layout| layout.ops.len());
        let info = js_sys::Object::new();
        let _ = js_sys::Reflect::set(
            &info,
            &"pages".into(),
            &wasm_bindgen::JsValue::from_f64(pages as f64),
        );
        let _ = js_sys::Reflect::set(
            &info,
            &"ops".into(),
            &wasm_bindgen::JsValue::from_f64(operations as f64),
        );
        let _ = js_sys::Reflect::set(&js_sys::global(), &"guitarscorePagePreview".into(), &info);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = layout;
    }
}

/// The draft's pages as they would print: the same tracks and options as the PDF export
/// (`print_options`), laid out again only when those, the song or the music font change.
/// Its own cache: the score's view keeps its layout.
#[derive(Debug, Default)]
pub(super) struct PagePreview {
    cache: LayoutCache,
    shown: Option<Shown>,
}

/// What the preview shows and what it was laid out from.
#[derive(Debug)]
struct Shown {
    tracks: Vec<usize>,
    options: LayoutOptions,
    revision: u64,
    music: MusicFontChoice,
    layout: Arc<Layout>,
}

impl PagePreview {
    /// The pages of `tracks` (editor `revision`, the first track leading) laid out with
    /// `options` (the print options with the draft's page setup).
    pub(super) fn layout(
        &mut self,
        song: &Song,
        revision: u64,
        tracks: Vec<usize>,
        options: LayoutOptions,
        fonts: &Fonts,
        music: MusicFontChoice,
    ) -> Option<Arc<Layout>> {
        let fresh = self.shown.as_ref().is_some_and(|shown| {
            shown.tracks == tracks
                && shown.options == options
                && shown.revision == revision
                && shown.music == music
        });
        if !fresh {
            let indices: Vec<TrackIndex> = tracks.iter().copied().map(TrackIndex::new).collect();
            let first = *indices.first()?;
            let cache = &mut self.cache;
            // A bug in layout must not take the settings window down. A browser cannot
            // unwind (a panic aborts the page), so `catch_unwind` would be a lie there:
            // the layout has to be panic-free, and its tests keep it so.
            #[cfg(not(target_arch = "wasm32"))]
            let laid_out = catch_unwind(AssertUnwindSafe(|| {
                cache.layout_tracks(song, &indices, first, &options, fonts)
            }));
            #[cfg(target_arch = "wasm32")]
            let laid_out = Ok::<_, ()>(cache.layout_tracks(song, &indices, first, &options, fonts));
            let Ok(Ok(layout)) = laid_out else {
                self.cache = LayoutCache::default();
                self.shown = None;
                return None;
            };
            self.shown = Some(Shown {
                tracks,
                options,
                revision,
                music,
                layout: Arc::new(layout),
            });
        }
        self.shown.as_ref().map(|shown| Arc::clone(&shown.layout))
    }
}

/// The parts of the page tab. The last one is the app's: it applies to every song.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum PagePart {
    #[default]
    Paper,
    Score,
    Lines,
    Look,
}

impl PagePart {
    const ALL: [(PagePart, &str); 4] = [
        (PagePart::Paper, "Paper and margins"),
        (PagePart::Score, "Score"),
        (PagePart::Lines, "Header and footer"),
        (PagePart::Look, "Spacing and font"),
    ];
}

/// What was chosen on the page tab, beside the song's page setup.
#[derive(Debug, Default)]
pub(super) struct PageAnswer {
    /// Another music font.
    pub(super) music: Option<MusicFontChoice>,
    /// Another room for the notes.
    pub(super) spacing: Option<NoteSpacing>,
    /// The layout arranger was asked for.
    pub(super) arrange: bool,
}

/// The slider for the room between the notes; the step chosen, if it is another.
fn spacing_slider(ui: &mut Ui, spacing: NoteSpacing) -> Option<NoteSpacing> {
    ui.label(RichText::new("Note spacing").strong());
    ui.label(
        RichText::new(
            "How much room the notes get, on screen and in PDFs, for every song and track. On \
             pages, lines with a fixed number of bars stay as they are.",
        )
        .weak(),
    );
    let steps = NoteSpacing::ALL;
    let mut at = steps
        .iter()
        .position(|step| *step == spacing)
        .unwrap_or_default();
    ui.horizontal(|ui| {
        let last = steps.len().saturating_sub(1);
        let slider = ui.add(super::grid::mixer::volume_slider(&mut at, 0..=last));
        ui.ctx().accesskit_node_builder(slider.id, |node| {
            node.set_label("Note spacing slider");
        });
        ui.label(steps.get(at).map_or("", |step| step.name()));
    });
    steps.get(at).copied().filter(|step| *step != spacing)
}

/// The cards of the music fonts; the one chosen, if it is another.
fn font_choice(ui: &mut Ui, music: MusicFontChoice) -> Option<MusicFontChoice> {
    if MusicFontChoice::available().len() < 2 {
        return None;
    }
    ui.label(RichText::new("Music font").strong());
    ui.label(
        RichText::new("How notation and tablature look, on screen and in PDFs, for every song.")
            .weak(),
    );
    let mut chosen = music;
    super::music_font_picker::picker(ui, &mut chosen).then_some(chosen)
}

/// The tab: the page fields, the header's and footer's lines, the note spacing and the music
/// font scroll beside
/// the preview, which stays in view; where there is no room beside it, it stands under them.
/// Not `editable`: the fields only show.
#[allow(clippy::too_many_arguments)]
pub(super) fn page_tab(
    ui: &mut Ui,
    part: &mut PagePart,
    page: &mut PageDraft,
    lines: &mut PageLines,
    preview: Option<&Layout>,
    has_song: bool,
    editable: bool,
    music: MusicFontChoice,
    spacing: NoteSpacing,
) -> PageAnswer {
    let mut answer = PageAnswer::default();
    let setup = &mut page.draft;
    let problem = setup.check().err();
    let room = ui.available_size();
    let beside = room.x >= FIELDS_WIDTH + PREVIEW_WIDTH + 24.0;
    let left = if beside {
        room.x - PREVIEW_WIDTH - 24.0
    } else {
        room.x
    };
    let valid = problem.is_none();
    let mut contents = |ui: &mut Ui| {
        super::style::sub_tabs(ui, part, &PagePart::ALL);
        ui.add_space(4.0);
        let shown = *part;
        egui::ScrollArea::vertical()
            .id_salt(("page_tab", format!("{shown:?}")))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if shown == PagePart::Look {
                    // The app's own, not the song's. They stand here, where the preview shows
                    // what they do.
                    answer.spacing = spacing_slider(ui, spacing);
                    ui.add_space(8.0);
                    answer.music = font_choice(ui, music);
                } else {
                    if !has_song {
                        ui.label(RichText::new("Open a song to set up its pages.").weak());
                    }
                    ui.add_enabled_ui(editable, |ui| {
                        match shown {
                            PagePart::Paper => paper_fields(ui, setup),
                            PagePart::Score => {
                                score_fields(ui, setup);
                                ui.add_space(8.0);
                                answer.arrange |= ui
                                    .button("Views and layouts…")
                                    .on_hover_text(
                                        "How many bars the lines of the song and of its \
                                         sections hold, and where a section starts",
                                    )
                                    .clicked();
                            }
                            PagePart::Lines => lines.show(ui),
                            PagePart::Look => {}
                        }
                        ui.add_space(8.0);
                        let usual = ui.button("Guitar Pro defaults").on_hover_text(
                            "Sets the paper, the score and the header and footer of this song \
                             back",
                        );
                        if usual.clicked() {
                            *setup = PageSetup::default();
                            lines.reset();
                        }
                    });
                }
                if let Some(problem) = &problem {
                    ui.colored_label(ui.visuals().error_fg_color, problem.to_string());
                }
                if !beside {
                    ui.add_space(8.0);
                    preview_panel(ui, preview, valid, music);
                }
            });
    };
    if beside {
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(left, room.y),
                egui::Layout::top_down(egui::Align::Min),
                &mut contents,
            );
            ui.add_space(8.0);
            ui.vertical(|ui| preview_panel(ui, preview, valid, music));
        });
    } else {
        contents(ui);
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_preview_is_laid_out_again_only_when_something_changed() {
        let song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 60).unwrap();
        let fonts = Fonts::bundled().unwrap();
        let on = |setup: PageSetup| LayoutOptions::default().with_page_setup(&setup).on_pages();
        let mut preview = PagePreview::default();
        let a4 = PageSetup::default();
        let bravura = MusicFontChoice::Bravura;
        let first = preview
            .layout(&song, 1, vec![0], on(a4), &fonts, bravura)
            .unwrap();
        let again = preview
            .layout(&song, 1, vec![0], on(a4), &fonts, bravura)
            .unwrap();
        assert!(
            Arc::ptr_eq(&first, &again),
            "nothing changed: the same layout"
        );
        let landscape = preview
            .layout(&song, 1, vec![0], on(a4.turned()), &fonts, bravura)
            .unwrap();
        assert!(landscape.pages[0].width > landscape.pages[0].height);
        assert!(landscape.pages.len() >= first.pages.len());
        let edited = preview
            .layout(&song, 2, vec![0], on(a4.turned()), &fonts, bravura)
            .unwrap();
        assert!(
            !Arc::ptr_eq(&landscape, &edited),
            "an edit lays it out again"
        );
        let rests = LayoutOptions {
            multi_bar_rests: true,
            ..on(a4.turned())
        };
        let with_rests = preview
            .layout(&song, 2, vec![0], rests, &fonts, bravura)
            .unwrap();
        assert!(
            !Arc::ptr_eq(&edited, &with_rests),
            "another view option lays it out again"
        );
        assert!(
            with_rests.pages.len() < edited.pages.len(),
            "60 empty bars as one multi-bar rest take fewer pages ({} vs {})",
            with_rests.pages.len(),
            edited.pages.len()
        );
        assert!(
            preview
                .layout(&song, 2, vec![7], on(a4), &fonts, bravura)
                .is_none(),
            "no track 8"
        );
        assert!(
            preview
                .layout(&song, 2, Vec::new(), on(a4), &fonts, bravura)
                .is_none(),
            "no track at all"
        );
    }

    #[test]
    fn a_draft_follows_the_song_and_applies_only_when_valid() {
        let mut page = PageDraft::new(PageSetup::default());
        let letter = PageSetup {
            width_mm: 216,
            height_mm: 279,
            ..PageSetup::default()
        };
        page.sync(letter);
        assert_eq!(page.draft, letter);
        assert!(page.command(letter).is_none(), "nothing changed");
        page.draft.margins.left = 20;
        page.sync(letter);
        assert_eq!(page.draft.margins.left, 20, "still being changed");
        assert!(page.command(letter).is_some());
        page.draft.width_mm = 10;
        assert!(
            page.command(letter).is_none(),
            "invalid drafts do not apply"
        );
    }
}
