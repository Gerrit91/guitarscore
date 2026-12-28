//! Tools › Convert files…: converts every readable file in a folder to one Guitar Pro
//! format, as `gscore-cli convert-all` does. The folders are chosen with folder dialogs, the
//! conversion runs in the background with progress and Cancel (finishing the file being
//! written first), and the window then lists the counts and what was skipped or failed with
//! the reasons. Existing files are never overwritten. Desktop only.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::{Margin, RichText, vec2};
use gscore_session::FileFormat;

use super::GuitarScoreApp;
use super::style;
use crate::tasks::{BatchIssue, BatchIssueKind, BatchProgress, BatchReport};

/// The window's content width and its result list height.
const WIDTH: f32 = 620.0;
const LIST_HEIGHT: f32 = 170.0;
/// The formats the batch converter writes, in menu order.
const FORMATS: [(FileFormat, &str); 5] = [
    (FileFormat::Gp, "Guitar Pro 7 (.gp)"),
    (FileFormat::Gpx, "Guitar Pro 6 (.gpx)"),
    (FileFormat::Gp5, "Guitar Pro 5 (.gp5)"),
    (FileFormat::Gp4, "Guitar Pro 4 (.gp4)"),
    (FileFormat::Gp3, "Guitar Pro 3 (.gp3)"),
];

/// A batch conversion running in the background.
#[derive(Debug)]
pub(super) struct BatchJob {
    pub(super) id: u64,
    pub(super) progress: Arc<BatchProgress>,
}

/// The open Batch converter window.
#[derive(Debug)]
pub(super) struct BatchConvertWindow {
    /// Where the window is; `None` until it is centered on its first frame.
    pos: Option<egui::Pos2>,
    /// The folder to read.
    pub(in crate::app) input: Option<PathBuf>,
    /// The folder to write into.
    pub(in crate::app) output: Option<PathBuf>,
    /// The format to write.
    format: FileFormat,
    /// Search subfolders too.
    recursive: bool,
    /// Convert even when the format cannot keep everything.
    allow_losses: bool,
    /// The conversion running now, if one is.
    job: Option<BatchJob>,
    /// What the last finished conversion did.
    pub(in crate::app) report: Option<BatchReport>,
    /// Why it could not start or finish.
    pub(in crate::app) error: Option<String>,
}

impl Default for BatchConvertWindow {
    fn default() -> Self {
        BatchConvertWindow {
            pos: None,
            input: None,
            output: None,
            format: FileFormat::Gp,
            recursive: true,
            allow_losses: false,
            job: None,
            report: None,
            error: None,
        }
    }
}

impl GuitarScoreApp {
    /// Opens the Batch converter window (Tools › Convert files…).
    pub fn open_batch_convert(&mut self) {
        if self.batch_convert.is_none() {
            self.batch_convert = Some(BatchConvertWindow::default());
        }
    }

    /// Sets the folders the Batch converter reads from and writes to, as the folder dialogs
    /// do (for tests and scripts).
    #[doc(hidden)]
    pub fn set_batch_convert_folders(&mut self, input: PathBuf, output: PathBuf) {
        let window = self
            .batch_convert
            .get_or_insert_with(BatchConvertWindow::default);
        window.input = Some(input);
        window.output = Some(output);
        window.report = None;
        window.error = None;
    }

    /// Takes the result of a finished batch conversion, if it belongs to the window's job.
    pub(super) fn batch_converted(&mut self, id: u64, result: Result<BatchReport, String>) {
        let Some(window) = &mut self.batch_convert else {
            return;
        };
        if window.job.as_ref().is_none_or(|job| job.id != id) {
            return;
        }
        window.job = None;
        match result {
            Ok(report) => {
                window.report = Some(report);
                window.error = None;
            }
            Err(error) => window.error = Some(error),
        }
    }

    /// Starts the conversion of `window`'s folders in the background.
    fn start_batch_convert(&mut self, window: &mut BatchConvertWindow, ctx: &egui::Context) {
        let (Some(input), Some(output)) = (window.input.clone(), window.output.clone()) else {
            return;
        };
        let id = self.next_batch_convert.wrapping_add(1);
        self.next_batch_convert = id;
        let progress = Arc::new(BatchProgress::default());
        match self.tasks.convert_folder(
            crate::tasks::BatchConversion {
                id,
                folder: input,
                output,
                format: window.format,
                recursive: window.recursive,
                allow_losses: window.allow_losses,
                progress: Arc::clone(&progress),
            },
            ctx,
        ) {
            Ok(()) => {
                window.job = Some(BatchJob { id, progress });
                window.report = None;
                window.error = None;
            }
            Err(error) => window.error = Some(error),
        }
    }

    /// The Batch converter window, while it is open.
    pub(super) fn show_batch_convert(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self.batch_convert.take() else {
            return;
        };
        let title = "Convert files";
        let size = vec2(WIDTH + 32.0, 440.0);
        let pos = *window
            .pos
            .get_or_insert_with(|| style::centered_window_pos(ctx, size));
        let mut close = false;
        let mut pick_input = false;
        let mut pick_output = false;
        let mut start = false;
        let mut cancel = false;
        let running = window.job.is_some();
        egui::Window::new(title)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .current_pos(pos)
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                if style::window_title_bar(ui, title, &mut window.pos) {
                    close = true;
                }
                let escape = style::dialog_body(ui, Margin::symmetric(16, 12), |ui| {
                    ui.set_width(WIDTH);
                    ui.label(
                        RichText::new(
                            "Convert every readable file in a folder (Guitar Pro, TuxGuitar, \
                             MIDI and MusicXML). Existing files are never overwritten.",
                        )
                        .weak(),
                    );
                    ui.add_space(8.0);
                    ui.add_enabled_ui(!running, |ui| {
                        ui.horizontal(|ui| {
                            if ui.button("Folder to read…").clicked() {
                                pick_input = true;
                            }
                            path_label(ui, window.input.as_deref(), "No folder chosen");
                        });
                        ui.horizontal(|ui| {
                            if ui.button("Folder to write…").clicked() {
                                pick_output = true;
                            }
                            path_label(ui, window.output.as_deref(), "No folder chosen");
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Format").color(style::tokens(ui).text_weak));
                            let shown = FORMATS
                                .iter()
                                .find(|(format, _)| *format == window.format)
                                .map_or("", |(_, label)| *label);
                            let combo = egui::ComboBox::from_id_salt("batch_format")
                                .selected_text(shown)
                                .width(220.0)
                                .show_ui(ui, |ui| {
                                    for (format, label) in FORMATS {
                                        ui.selectable_value(&mut window.format, format, label);
                                    }
                                });
                            ui.ctx().accesskit_node_builder(combo.response.id, |node| {
                                node.set_label("Format");
                            });
                        });
                        ui.add_space(6.0);
                        style::check_box(
                            ui,
                            &mut window.recursive,
                            RichText::new("Include subfolders"),
                        );
                        style::check_box(
                            ui,
                            &mut window.allow_losses,
                            RichText::new("Convert even when the format cannot keep everything"),
                        );
                    });
                    if let Some(job) = &window.job {
                        ui.add_space(10.0);
                        let (done, total) = job.progress.counts();
                        let text = if total == 0 {
                            "Converting…".to_owned()
                        } else {
                            format!("{done} of {total}")
                        };
                        ui.label(RichText::new(text).strong());
                        let fraction = if total == 0 {
                            0.0
                        } else {
                            done.min(total) as f32 / total as f32
                        };
                        ui.add(
                            egui::ProgressBar::new(fraction)
                                .desired_height(6.0)
                                .fill(style::tokens(ui).accent),
                        );
                        if job.progress.cancelled() {
                            ui.label(RichText::new("Cancelling…").weak());
                        } else if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                    }
                    if let Some(error) = &window.error {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    }
                    if let Some(report) = &window.report {
                        ui.add_space(8.0);
                        ui.separator();
                        ui.add_space(4.0);
                        let counts = format!(
                            "Converted {}, skipped {}, failed {}.",
                            report.converted, report.skipped, report.failed
                        );
                        let counts = if report.cancelled {
                            format!("Cancelled. {counts}")
                        } else {
                            counts
                        };
                        ui.label(RichText::new(counts).strong());
                        if !report.issues.is_empty() {
                            ui.label(
                                RichText::new(format!(
                                    "Skipped or failed ({}):",
                                    report.issues.len()
                                ))
                                .weak(),
                            );
                            egui::ScrollArea::vertical()
                                .id_salt("batch_issues")
                                .max_height(LIST_HEIGHT)
                                .show(ui, |ui| {
                                    for issue in &report.issues {
                                        issue_row(ui, issue);
                                    }
                                });
                        }
                    }
                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let ready = !running && window.input.is_some() && window.output.is_some();
                        let tokens = style::tokens(ui);
                        let convert =
                            egui::Button::new(RichText::new("Convert").color(tokens.on_accent))
                                .fill(tokens.accent);
                        if ui.add_enabled(ready, convert).clicked() {
                            start = true;
                        }
                        if ui.button("Close").clicked() {
                            close = true;
                        }
                    });
                });
                close |= escape;
            });
        if pick_input && let Err(error) = self.tasks.pick_batch_folder(true, ctx) {
            window.error = Some(error);
        }
        if pick_output && let Err(error) = self.tasks.pick_batch_folder(false, ctx) {
            window.error = Some(error);
        }
        if cancel && let Some(job) = &window.job {
            job.progress.cancel();
        }
        if start {
            self.start_batch_convert(&mut window, ctx);
        }
        if close {
            if let Some(job) = &window.job {
                job.progress.cancel();
            }
            return;
        }
        self.batch_convert = Some(window);
    }
}

/// A folder path beside its button, or a weak placeholder when none is chosen.
fn path_label(ui: &mut egui::Ui, path: Option<&Path>, empty: &str) {
    match path {
        Some(path) => {
            let path = path.display().to_string();
            ui.add(egui::Label::new(&path).truncate())
                .on_hover_text(path);
        }
        None => {
            ui.label(RichText::new(empty).weak());
        }
    }
}

/// One skipped or failed path with its reason.
fn issue_row(ui: &mut egui::Ui, issue: &BatchIssue) {
    let kind = match issue.kind {
        BatchIssueKind::Skipped => "Skipped",
        BatchIssueKind::Failed => "Failed",
    };
    ui.add(egui::Label::new(format!("{kind} {}: {}", issue.path.display(), issue.reason)).wrap());
}
