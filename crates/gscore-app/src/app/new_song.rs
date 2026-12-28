//! The "New song" dialog: asks for a title and a starting tempo before the song exists,
//! then creates a one-track score, or a copy
//! of a template, in a new tab. The fields start as "New Song" and 120 BPM,
//! so the song can be created without typing.

use egui::Margin;
use gscore_model::{MAX_TEMPO, Song};

use super::GuitarScoreApp;
use super::icons::{self, Icon};
use super::{style, templates};

/// The dialog's size; it opens centered.
const DIALOG_SIZE: egui::Vec2 = egui::vec2(380.0, 210.0);

/// The tempo of a song without a template.
const TEMPO: u32 = 120;
/// The most height the list of templates takes before it scrolls.
const LIST_HEIGHT: f32 = 170.0;

/// What was clicked in the list of templates.
enum Picked {
    /// One guitar track, no template.
    Plain,
    Template(String),
    Delete(String),
}

/// The open new-song dialog.
#[derive(Debug)]
pub(super) struct NewSongDialog {
    title: String,
    tempo: u32,
    /// The names of the templates there are.
    templates: Vec<String>,
    /// The template chosen and its song; `None`: one guitar track.
    chosen: Option<(String, Song)>,
    /// Where the window is; `None` until it is centered on its first frame.
    pos: Option<egui::Pos2>,
    /// Whether the title field has been focused yet.
    focused: bool,
}

impl NewSongDialog {
    /// The dialog, offering `templates`.
    pub(super) fn new(templates: Vec<String>) -> Self {
        NewSongDialog {
            title: "New Song".to_owned(),
            tempo: TEMPO,
            templates,
            chosen: None,
            pos: None,
            focused: false,
        }
    }
}

impl GuitarScoreApp {
    /// The new-song dialog, if it is open.
    pub(super) fn show_new_song_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.new_song_dialog.take() else {
            return;
        };
        let pos = *dialog
            .pos
            .get_or_insert_with(|| style::centered_window_pos(ctx, DIALOG_SIZE));
        let mut close = false;
        let mut create = false;
        let mut picked = None;
        egui::Window::new("New song")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .default_size(DIALOG_SIZE)
            .current_pos(pos)
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                if style::window_title_bar(ui, "New song", &mut dialog.pos) {
                    close = true;
                }
                let escape = style::dialog_body(ui, Margin::symmetric(16, 12), |ui| {
                    ui.label(egui::RichText::new("Title").weak());
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut dialog.title)
                            .hint_text("Title")
                            .desired_width(f32::INFINITY),
                    );
                    ui.ctx().accesskit_node_builder(response.id, |node| {
                        node.set_label("New song title");
                    });
                    if !dialog.focused {
                        response.request_focus();
                        dialog.focused = true;
                    }
                    if response.lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter))
                    {
                        create = true;
                    }

                    ui.add_space(8.0);
                    ui.label(egui::RichText::new("Tempo").weak());
                    let response = ui.add(
                        egui::DragValue::new(&mut dialog.tempo)
                            .range(1..=MAX_TEMPO)
                            .suffix(" BPM"),
                    );
                    ui.ctx()
                        .accesskit_node_builder(response.id, |node| node.set_label("Tempo"));
                    if response.lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter))
                    {
                        create = true;
                    }

                    if !dialog.templates.is_empty() {
                        ui.add_space(8.0);
                        ui.label(egui::RichText::new("Start with").weak());
                        picked = template_list(ui, &dialog);
                    }

                    ui.add_space(10.0);
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("Create").clicked() {
                            create = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
                close |= escape;
            });
        if create {
            let title = dialog.title.trim().to_owned();
            let tempo = dialog.tempo;
            let template = dialog.chosen.map(|(_, song)| song);
            self.create_new_song(title, tempo, template);
            return;
        }
        if let (Some(picked), Some(folder)) = (picked, self.templates_folder.clone()) {
            let outcome = match picked {
                Picked::Plain => {
                    dialog.chosen = None;
                    dialog.tempo = TEMPO;
                    Ok(())
                }
                Picked::Template(name) => templates::read(&folder, &name).map(|song| {
                    dialog.tempo = song.info().tempo;
                    dialog.chosen = Some((name, song));
                }),
                Picked::Delete(name) => {
                    let deleted = templates::delete(&folder, &name);
                    dialog.templates = templates::names(&folder);
                    if dialog.chosen.as_ref().is_some_and(|(it, _)| *it == name) {
                        dialog.chosen = None;
                    }
                    deleted
                }
            };
            if let Err(error) = outcome {
                self.notice = Some(format!("The template cannot be used: {error}"));
            }
        }
        if close {
            self.new_song_dialog = None;
            return;
        }
        self.new_song_dialog = Some(dialog);
    }
}

/// The list to start with: one guitar track, or a template, each with a trash can.
fn template_list(ui: &mut egui::Ui, dialog: &NewSongDialog) -> Option<Picked> {
    let mut picked = None;
    let chosen = dialog.chosen.as_ref().map(|(name, _)| name);
    egui::ScrollArea::vertical()
        .id_salt("templates")
        .max_height(LIST_HEIGHT)
        .show(ui, |ui| {
            if ui
                .selectable_label(chosen.is_none(), "One guitar track")
                .clicked()
            {
                picked = Some(Picked::Plain);
            }
            for name in &dialog.templates {
                ui.horizontal(|ui| {
                    if ui
                        .selectable_label(chosen == Some(name), name)
                        .on_hover_text("Its tracks, tunings, sounds, mix and page")
                        .clicked()
                    {
                        picked = Some(Picked::Template(name.clone()));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let label = format!("Delete template {name}");
                        if icons::button(ui, Icon::Delete, &label, "Delete this template").clicked()
                        {
                            picked = Some(Picked::Delete(name.clone()));
                        }
                    });
                });
            }
        });
    picked
}
