//! The "Compare with…" dialog (File menu): two song paths (prefilled with the active
//! song when it has a file), each with a native file picker, then Compare opens the
//! read-only diff tab.

use std::path::{Path, PathBuf};

use egui::{Margin, RichText};
use gscore_model::MAX_SONG_TEXT_CHARS;

use super::GuitarScoreApp;
use super::style;

/// The dialog's size; it opens centered.
const DIALOG_SIZE: egui::Vec2 = egui::vec2(560.0, 250.0);

/// Which field is next focused by the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Old,
    New,
}

/// The open Compare with dialog.
#[derive(Debug)]
pub(super) struct CompareDialog {
    old: String,
    new: String,
    /// Where the window is; `None` until centered on its first frame.
    pos: Option<egui::Pos2>,
    /// A field to focus once.
    focus: Option<Field>,
}

impl CompareDialog {
    pub(super) fn new(active: Option<&Path>) -> Self {
        let old = active
            .map(|path| path.display().to_string())
            .unwrap_or_default();
        let focus = if old.is_empty() {
            Field::Old
        } else {
            Field::New
        };
        CompareDialog {
            old,
            new: String::new(),
            pos: None,
            focus: Some(focus),
        }
    }
}

impl GuitarScoreApp {
    /// Opens File › Compare with…, prefilled with the active song's file when it has one.
    pub(super) fn open_compare_dialog(&mut self, ctx: &egui::Context) {
        let active = self
            .tabs
            .get(self.active)
            .and_then(|tab| tab.document.reopen_path())
            .map(Path::to_path_buf);
        self.compare_dialog = Some(CompareDialog::new(active.as_deref()));
        ctx.request_repaint();
    }

    /// A file chosen by the dialog's picker fills its field.
    pub(super) fn compare_dialog_picked(&mut self, old: bool, path: PathBuf) {
        let Some(dialog) = self.compare_dialog.as_mut() else {
            return;
        };
        let text: String = path.display().to_string();
        if old {
            dialog.old = text;
            dialog.focus = Some(Field::New);
        } else {
            dialog.new = text;
        }
    }

    /// The Compare with dialog, while it is open.
    pub(super) fn show_compare_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.compare_dialog.take() else {
            return;
        };
        let pos = *dialog
            .pos
            .get_or_insert_with(|| style::centered_window_pos(ctx, DIALOG_SIZE));
        let mut close = false;
        let mut submit = false;
        let mut browse: Option<bool> = None;
        egui::Window::new("Compare with")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .default_size(DIALOG_SIZE)
            .current_pos(pos)
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                if style::window_title_bar(ui, "Compare with", &mut dialog.pos) {
                    close = true;
                }
                let escape = style::dialog_body(ui, Margin::symmetric(16, 12), |ui| {
                    ui.label(
                        RichText::new("Compare two Guitar Pro songs in a read-only diff tab.")
                            .weak(),
                    );
                    ui.add_space(6.0);
                    let mut field = |ui: &mut egui::Ui,
                                     label: &str,
                                     accessible: &str,
                                     browse_label: &str,
                                     text: &mut String,
                                     focus: &mut Option<Field>,
                                     which: Field|
                     -> bool {
                        ui.label(RichText::new(label).weak());
                        let mut clicked = false;
                        ui.horizontal(|ui| {
                            let response = ui.add(
                                egui::TextEdit::singleline(text)
                                    .hint_text(label)
                                    .desired_width(f32::INFINITY)
                                    .char_limit(MAX_SONG_TEXT_CHARS.max(4096)),
                            );
                            ui.ctx().accesskit_node_builder(response.id, |node| {
                                node.set_label(accessible);
                            });
                            if *focus == Some(which) {
                                response.request_focus();
                                *focus = None;
                            }
                            if response.lost_focus()
                                && ui.input(|input| input.key_pressed(egui::Key::Enter))
                            {
                                submit = true;
                            }
                            if ui.button(browse_label).clicked() {
                                clicked = true;
                            }
                        });
                        ui.add_space(6.0);
                        clicked
                    };
                    if field(
                        ui,
                        "Old song",
                        "Old song path",
                        "Browse old…",
                        &mut dialog.old,
                        &mut dialog.focus,
                        Field::Old,
                    ) {
                        browse = Some(true);
                    }
                    if field(
                        ui,
                        "New song",
                        "New song path",
                        "Browse new…",
                        &mut dialog.new,
                        &mut dialog.focus,
                        Field::New,
                    ) {
                        browse = Some(false);
                    }
                    ui.add_space(4.0);
                    ui.separator();
                    let ready = !dialog.old.trim().is_empty() && !dialog.new.trim().is_empty();
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(ready, egui::Button::new("Compare"))
                            .on_disabled_hover_text("Choose both songs first")
                            .clicked()
                        {
                            submit = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
                close |= escape;
            });
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(old) = browse
            && let Err(error) = self.tasks.pick_compare_file(old, ctx)
        {
            self.notice = Some(error);
        }
        #[cfg(target_arch = "wasm32")]
        let _ = browse;
        if submit {
            let old = dialog.old.trim().to_owned();
            let new = dialog.new.trim().to_owned();
            if !old.is_empty() && !new.is_empty() {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    self.open_diff(PathBuf::from(old), PathBuf::from(new), None, ctx);
                    self.compare_dialog = None;
                    return;
                }
                #[cfg(target_arch = "wasm32")]
                {
                    let _ = (old, new);
                    self.notice = Some(
                        "Comparing files is not available in the browser build yet".to_owned(),
                    );
                }
            }
        }
        if close {
            self.compare_dialog = None;
            return;
        }
        self.compare_dialog = Some(dialog);
    }
}
