//! Templates for new songs: any song's tracks, tunings, sounds, mix and page without its
//! music ([`gscore_model::Song::template`]), kept as Guitar Pro files in a folder beside the
//! settings, so they can be copied to another computer like any song. File › Save as
//! template makes one; the New song window lists them. The browser has no such folder.

use std::path::{Path, PathBuf};

use egui::{Margin, RichText};
use gscore_model::Song;
use gscore_session::{Backup, FileFormat, SaveOptions};

use super::{GuitarScoreApp, style};

/// The window's size; it opens centered.
const SIZE: egui::Vec2 = egui::vec2(380.0, 190.0);
/// The longest name, in characters (a file name on every system).
const MAX_NAME: usize = 80;

/// The open "Save as template" window.
#[derive(Debug)]
pub(super) struct SaveTemplate {
    name: String,
    /// The templates there are, to say when one is replaced.
    existing: Vec<String>,
    pos: Option<egui::Pos2>,
    focused: bool,
}

/// The templates in `folder`, by name.
pub(super) fn names(folder: &Path) -> Vec<String> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut names: Vec<String> = files
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "gp"))
        .filter_map(|path| Some(path.file_stem()?.to_str()?.to_owned()))
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names
}

/// `name` as a file name: characters a system refuses become dashes. `None` when nothing is
/// left of it.
fn file_name(name: &str) -> Option<String> {
    let name: String = name
        .chars()
        .map(|c| {
            if c.is_control() || r#"/\:*?"<>|"#.contains(c) {
                '-'
            } else {
                c
            }
        })
        .take(MAX_NAME)
        .collect();
    // A dot at the start hides a file, one at the end (or a space) is lost on Windows.
    let name = name.trim_matches([' ', '.']);
    (!name.is_empty()).then(|| name.to_owned())
}

/// Where the template called `name` is.
fn path_of(folder: &Path, name: &str) -> PathBuf {
    folder.join(format!("{name}.gp"))
}

/// Reads the template called `name`.
pub(super) fn read(folder: &Path, name: &str) -> Result<Song, String> {
    let imported = gscore_session::open(&path_of(folder, name)).map_err(|e| e.to_string())?;
    Ok(imported.song)
}

/// Deletes the template called `name`.
pub(super) fn delete(folder: &Path, name: &str) -> Result<(), String> {
    std::fs::remove_file(path_of(folder, name)).map_err(|e| e.to_string())
}

impl GuitarScoreApp {
    /// Keeps templates in `folder` (made with the first one); `None`: no templates.
    pub fn set_templates_folder(&mut self, folder: Option<PathBuf>) {
        self.templates_folder = folder;
    }

    /// Whether "Save as template" can be offered.
    pub(super) fn can_save_template(&self) -> bool {
        self.templates_folder.is_some() && self.document().is_some()
    }

    /// Asks for the name of a template made of the active tab's song.
    pub(super) fn ask_save_template(&mut self) {
        let (Some(folder), Some(document)) = (&self.templates_folder, self.document()) else {
            return;
        };
        self.save_template = Some(SaveTemplate {
            name: document.song().title().trim().to_owned(),
            existing: names(folder),
            pos: None,
            focused: false,
        });
    }

    /// The "Save as template" window, if it is open.
    pub(super) fn show_save_template(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self.save_template.take() else {
            return;
        };
        let pos = *window
            .pos
            .get_or_insert_with(|| style::centered_window_pos(ctx, SIZE));
        let title = "Save as template";
        let mut close = false;
        let mut save = false;
        let name = file_name(&window.name);
        egui::Window::new(title)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .default_size(SIZE)
            .current_pos(pos)
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                close |= style::window_title_bar(ui, title, &mut window.pos);
                close |= style::dialog_body(ui, Margin::symmetric(16, 12), |ui| {
                    ui.label(
                        RichText::new(
                            "Keeps the tracks, tunings, sounds, mix and page of this song for \
                             new songs, without the notes.",
                        )
                        .weak(),
                    );
                    ui.add_space(8.0);
                    let field = ui.add(
                        egui::TextEdit::singleline(&mut window.name)
                            .hint_text("Name")
                            .char_limit(MAX_NAME)
                            .desired_width(f32::INFINITY),
                    );
                    ui.ctx()
                        .accesskit_node_builder(field.id, |node| node.set_label("Template name"));
                    if !window.focused {
                        field.request_focus();
                        window.focused = true;
                    }
                    let enter =
                        field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    let taken = name
                        .as_ref()
                        .is_some_and(|name| window.existing.contains(name));
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        let label = if taken { "Replace" } else { "Save template" };
                        let button = ui.add_enabled(name.is_some(), egui::Button::new(label));
                        save = button.clicked() || (enter && name.is_some());
                        close |= ui.button("Cancel").clicked();
                        if taken {
                            ui.label(RichText::new("There is one with this name.").weak());
                        }
                    });
                });
            });
        if let (true, Some(name)) = (save, name) {
            match self.write_template(&name) {
                Ok(()) => self.status = Some(format!("Saved the template {name}")),
                Err(error) => {
                    self.notice = Some(format!("Could not save the template: {error}"));
                }
            }
            return;
        }
        if !close {
            self.save_template = Some(window);
        }
    }

    /// Writes the active tab's song as the template `name`, its sounds as they are now.
    fn write_template(&mut self, name: &str) -> Result<(), String> {
        // What the plugins' open editors changed is in the song first.
        self.take_plugin_states_before_saving();
        let folder = self.templates_folder.clone().ok_or("no folder for them")?;
        let tab = self.tabs.get(self.active).ok_or("no song is open")?;
        let (song, _) = self.song_with_state_checked(tab);
        let template = song.template().map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let options = SaveOptions {
            format: FileFormat::Gp,
            allow_losses: true,
        };
        gscore_session::save_with_backup(&template, &path_of(&folder, name), options, Backup::Never)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn a_name_becomes_a_file_name_every_system_takes() {
        assert_eq!(
            file_name(" Band 2/3: live? "),
            Some("Band 2-3- live-".into())
        );
        assert_eq!(file_name("..").as_deref(), None);
        assert_eq!(file_name("  "), None);
        assert_eq!(file_name("Größe E♭").as_deref(), Some("Größe E♭"));
    }

    #[test]
    fn a_missing_folder_has_no_templates() {
        assert!(names(Path::new("/nonexistent/templates")).is_empty());
    }
}
