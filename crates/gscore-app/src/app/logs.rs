//! The application-log window (Help › Show app logs): the log files of this and the last
//! runs, with the current one shown so a bug report can be checked or copied.
//!
//! Reading happens only when the window opens, the file is chosen or Refresh is pressed; a
//! bounded tail keeps a huge log from being loaded into the window.

use std::path::PathBuf;

use egui::{Margin, RichText};

use super::GuitarScoreApp;
use super::style;

/// The window's first size.
const LOGS_SIZE: egui::Vec2 = egui::vec2(820.0, 560.0);
/// How much of a log file is shown: the newest part, which holds the failure.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
const MAX_LOG_BYTES: u64 = 256 * 1024;

/// One log file the window can show.
#[derive(Debug, Clone)]
struct LogFile {
    path: PathBuf,
    label: String,
}

/// The open application-log window.
#[derive(Default)]
pub(super) struct LogsWindow {
    /// Where the window is; `None` until it is centered on its first frame.
    pos: Option<egui::Pos2>,
    files: Vec<LogFile>,
    selected: usize,
    text: String,
}

impl std::fmt::Debug for LogsWindow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LogsWindow")
            .field("pos", &self.pos)
            .field("files", &self.files)
            .field("selected", &self.selected)
            .field("chars", &self.text.chars().count())
            .finish()
    }
}

impl LogsWindow {
    /// Finds the log files and reads the newest (or the selected one when it still exists).
    fn reload(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let selected = self.files.get(self.selected).map(|file| file.path.clone());
            self.files = match gscore_session::default_log_dir() {
                Some(dir) => log_files_in(&dir),
                None => Vec::new(),
            };
            self.selected = selected
                .and_then(|path| self.files.iter().position(|file| file.path == path))
                .unwrap_or(0);
            self.read_selected();
        }
        #[cfg(target_arch = "wasm32")]
        {
            self.files.clear();
            self.selected = 0;
            self.text = "The browser build keeps no log file; use the browser's developer \
                         tools for its console."
                .to_owned();
        }
    }

    /// Reads the selected file's newest part.
    fn read_selected(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let Some(file) = self.files.get(self.selected) else {
                self.text = match gscore_session::default_log_dir() {
                    Some(dir) => format!("No log file in {} yet.", dir.display()),
                    None => "No log folder is configured for this run.".to_owned(),
                };
                return;
            };
            self.text = match read_tail(&file.path, MAX_LOG_BYTES) {
                Ok((text, _truncated)) => text,
                Err(error) => format!("Cannot read {}: {error}", file.path.display()),
            };
        }
    }
}

/// The log files in `dir`, newest first: `gscore.log`, its rotations and per-instance logs.
#[cfg(not(target_arch = "wasm32"))]
fn log_files_in(dir: &std::path::Path) -> Vec<LogFile> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<(crate::SystemTime, PathBuf)> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                return false;
            };
            name.starts_with("gscore") && name.ends_with(".log")
        })
        .filter_map(|path| {
            let modified = std::fs::metadata(&path).ok()?.modified().ok()?;
            Some((modified, path))
        })
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    files
        .into_iter()
        .map(|(_, path)| LogFile {
            label: path.file_name().map_or_else(
                || path.display().to_string(),
                |name| name.to_string_lossy().into_owned(),
            ),
            path,
        })
        .collect()
}

/// The newest `limit` bytes of `path`, read as UTF-8 (invalid bytes are replaced), and
/// whether anything before them was left out.
#[cfg(not(target_arch = "wasm32"))]
fn read_tail(path: &std::path::Path, limit: u64) -> std::io::Result<(String, bool)> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path)?;
    let len = file.metadata()?.len();
    let start = len.saturating_sub(limit);
    if start > 0 {
        file.seek(SeekFrom::Start(start))?;
    }
    let mut bytes = Vec::with_capacity(usize::try_from(len.saturating_sub(start)).unwrap_or(0));
    file.take(limit).read_to_end(&mut bytes)?;
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    if start > 0 {
        text.insert_str(0, "… (earlier lines not shown)\n\n");
    }
    Ok((text, start > 0))
}

impl GuitarScoreApp {
    /// Opens (or focuses) the application-log window.
    pub(super) fn open_logs(&mut self) {
        let mut window = self.logs.take().unwrap_or_default();
        window.reload();
        self.logs = Some(window);
    }

    /// The application-log window, if it is open.
    pub(super) fn show_logs(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self.logs.take() else {
            return;
        };
        if window.pos.is_none() {
            window.pos = Some(style::centered_window_pos(ctx, LOGS_SIZE));
        }
        let pos = window
            .pos
            .unwrap_or_else(|| style::centered_window_pos(ctx, LOGS_SIZE));
        let mut close = false;
        egui::Window::new("Application log")
            .title_bar(false)
            .collapsible(false)
            .resizable(true)
            .default_size(LOGS_SIZE)
            .min_size(egui::vec2(460.0, 280.0))
            .current_pos(pos)
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                if style::window_title_bar(ui, "Application log", &mut window.pos) {
                    close = true;
                }
                close |= style::dialog_body(ui, Margin::symmetric(16, 12), |ui| {
                    ui.horizontal(|ui| {
                        let current = window
                            .files
                            .get(window.selected)
                            .map_or_else(|| "No log file".to_owned(), |file| file.label.clone());
                        let mut choice = window.selected;
                        let combo = ui.add_enabled_ui(!window.files.is_empty(), |ui| {
                            egui::ComboBox::from_id_salt("log-file")
                                .selected_text(current)
                                .show_ui(ui, |ui| {
                                    for (index, file) in window.files.iter().enumerate() {
                                        ui.selectable_value(&mut choice, index, &file.label);
                                    }
                                })
                        });
                        ui.ctx()
                            .accesskit_node_builder(combo.inner.response.id, |node| {
                                node.set_label("Log file");
                            });
                        if choice != window.selected {
                            window.selected = choice;
                            window.read_selected();
                        }
                        if ui
                            .button("Refresh")
                            .on_hover_text("Read the log again")
                            .clicked()
                        {
                            window.reload();
                        }
                        if ui
                            .button("Copy")
                            .on_hover_text("Copy the shown log to the clipboard")
                            .clicked()
                        {
                            ctx.copy_text(window.text.clone());
                        }
                        if let Some(file) = window.files.get(window.selected) {
                            ui.label(RichText::new(file.path.display().to_string()).weak());
                        }
                    });
                    ui.separator();
                    egui::ScrollArea::both()
                        .auto_shrink([false, false])
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(RichText::new(&window.text).monospace())
                                    .wrap_mode(egui::TextWrapMode::Extend),
                            );
                        });
                });
            });
        if !close {
            self.logs = Some(window);
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("gscore-logs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn only_our_log_files_are_offered_newest_first() {
        let dir = temp_dir("files");
        std::fs::write(dir.join("gscore.log"), b"new").unwrap();
        std::fs::write(dir.join("gscore.1.log"), b"old").unwrap();
        std::fs::write(dir.join("notes.txt"), b"not a log").unwrap();
        std::fs::write(dir.join("other.log"), b"not ours").unwrap();
        let files = log_files_in(&dir);
        assert_eq!(files.len(), 2);
        let names: Vec<&str> = files.iter().map(|file| file.label.as_str()).collect();
        assert!(names.contains(&"gscore.log"));
        assert!(names.contains(&"gscore.1.log"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_tail_is_bounded_and_says_what_was_left_out() {
        let dir = temp_dir("tail");
        let path = dir.join("gscore.log");
        std::fs::write(&path, "0123456789").unwrap();
        assert_eq!(
            read_tail(&path, 100).unwrap(),
            ("0123456789".to_owned(), false)
        );
        let (text, truncated) = read_tail(&path, 4).unwrap();
        assert!(truncated);
        assert!(text.ends_with("6789"));
        assert!(text.contains("earlier lines not shown"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
