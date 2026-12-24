//! Open, save and export file pickers for scores.

#[cfg(not(target_arch = "wasm32"))]
use super::MergeSides;
#[cfg(target_arch = "wasm32")]
use super::read_web_file;
use super::{Event, MIDI_EXTENSIONS, Picked, SCORE_EXTENSIONS, TUXGUITAR_EXTENSIONS, Tasks};
#[cfg(target_arch = "wasm32")]
use std::path::PathBuf;

impl Tasks {
    /// Shows the file dialog in the background.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pick_file(&mut self, ctx: &egui::Context) -> Result<(), String> {
        self.pick_files(ctx, "Open Guitar Pro files", "Guitar Pro", SCORE_EXTENSIONS)
    }

    /// Shows the Compare with dialog's picker for the old or new song.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pick_compare_file(&mut self, ctx: &egui::Context) -> Result<(), String> {
        let dialog = craft_dialogs::FileDialog::open()
            .title("Choose the song to compare the open song with")
            .filter("Guitar Pro", SCORE_EXTENSIONS);
        self.ask(ctx, dialog, |paths| {
            Event::PickedCompareFile(paths.into_iter().next().map(Picked::from_path))
        })
    }

    /// Asks for the original version of a merge's two songs (the one both started from).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pick_merge_original(
        &mut self,
        sides: MergeSides,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let dialog = craft_dialogs::FileDialog::open()
            .title("Choose the original version both songs started from")
            .filter("Guitar Pro", SCORE_EXTENSIONS);
        self.ask(ctx, dialog, move |paths| Event::PickedMergeOriginal {
            picked: paths.into_iter().next().map(Picked::from_path),
            sides: Box::new(sides),
        })
    }

    /// Opens only MIDI files (File › Import › MIDI).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pick_midi(&mut self, ctx: &egui::Context) -> Result<(), String> {
        self.pick_files(
            ctx,
            "Import a MIDI file",
            "Standard MIDI File",
            MIDI_EXTENSIONS,
        )
    }

    /// Opens only TuxGuitar files (File › Import › TuxGuitar).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pick_tuxguitar(&mut self, ctx: &egui::Context) -> Result<(), String> {
        self.pick_files(
            ctx,
            "Import a TuxGuitar file",
            "TuxGuitar",
            TUXGUITAR_EXTENSIONS,
        )
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn pick_files(
        &mut self,
        ctx: &egui::Context,
        title: &str,
        filter: &str,
        extensions: &'static [&'static str],
    ) -> Result<(), String> {
        let dialog = craft_dialogs::FileDialog::open_many()
            .title(title)
            .filter(filter, extensions);
        self.ask(ctx, dialog, |paths| Event::Picked {
            files: paths.into_iter().map(Picked::from_path).collect(),
            problem: None,
        })
    }

    /// Shows the save dialog in the background, suggesting `name`.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pick_save_file(
        &mut self,
        name: String,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let dialog = craft_dialogs::FileDialog::save()
            .title("Save as Guitar Pro 7 (.gp)")
            .filter("Guitar Pro 7", &["gp"])
            .file_name(name);
        self.ask_result(ctx, dialog, |answer| match answer {
            Ok(paths) => Event::PickedSave(paths.into_iter().next().map(Picked::from_path)),
            Err(error) => Event::SaveFailed(error),
        })
    }

    /// Shows the export dialog in the background, suggesting `name` and offering
    /// `format`'s file type.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pick_export_file(
        &mut self,
        format: crate::export::ExportFormat,
        name: String,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let dialog = craft_dialogs::FileDialog::save()
            .title(format!("Export as {}", format.label()))
            .filter(format.label(), &[format.extension()])
            .file_name(name);
        self.ask(ctx, dialog, move |paths| Event::PickedExport {
            format,
            picked: paths.into_iter().next().map(Picked::from_path),
        })
    }

    /// The browser's open dialog. The bytes arrive with the picker's answer, so the open
    /// does not have to read anything later.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn pick_file(&mut self, ctx: &egui::Context) -> Result<(), String> {
        self.pick_files(ctx, "Open Guitar Pro files", "Guitar Pro", SCORE_EXTENSIONS)
    }

    /// Opens only MIDI files (File › Import › MIDI).
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn pick_midi(&mut self, ctx: &egui::Context) -> Result<(), String> {
        self.pick_files(
            ctx,
            "Import a MIDI file",
            "Standard MIDI File",
            MIDI_EXTENSIONS,
        )
    }

    /// Opens only TuxGuitar files (File › Import › TuxGuitar).
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn pick_tuxguitar(&mut self, ctx: &egui::Context) -> Result<(), String> {
        self.pick_files(
            ctx,
            "Import a TuxGuitar file",
            "TuxGuitar",
            TUXGUITAR_EXTENSIONS,
        )
    }

    #[cfg(target_arch = "wasm32")]
    fn pick_files(
        &mut self,
        ctx: &egui::Context,
        title: &str,
        filter: &str,
        extensions: &'static [&'static str],
    ) -> Result<(), String> {
        let sender = self.sender.clone();
        let repaint = ctx.clone();
        let title = title.to_owned();
        let filter = filter.to_owned();
        wasm_bindgen_futures::spawn_local(async move {
            let handles = rfd::AsyncFileDialog::new()
                .set_title(title)
                .add_filter(filter, extensions)
                .pick_files()
                .await
                .unwrap_or_default();
            let mut files = Vec::new();
            let mut problems = Vec::new();
            for handle in handles {
                let name = handle.file_name();
                match read_web_file(&handle).await {
                    Ok(bytes) => files.push(Picked {
                        path: PathBuf::from(name),
                        bytes,
                    }),
                    Err(error) => problems.push(format!("cannot read {name}: {error}")),
                }
            }
            let problem = (!problems.is_empty()).then(|| problems.join("; "));
            let _ = sender.send(Event::Picked { files, problem });
            repaint.request_repaint();
        });
        self.running = self.running.saturating_add(1);
        Ok(())
    }

    /// The browser's SoundFont dialog (the site ships its own, so it is not offered).
    #[cfg(target_arch = "wasm32")]
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) fn pick_soundfont(&mut self, _ctx: &egui::Context) -> Result<(), String> {
        Err("choosing a SoundFont is not available in the browser build yet".to_owned())
    }

    /// Asks where to save the song. In a browser with the File System Access API this is a
    /// real save dialog, shown while the person's gesture is active, whose file is kept for
    /// the save that follows (and for later saves); elsewhere, or when the browser refuses
    /// the dialog, the save downloads the file under the suggested name.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn pick_save_file(
        &mut self,
        name: String,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let Some(promise) = crate::browser_save::ask(&name, "gp", "GuitarScore file") else {
            self.deliver(
                Event::PickedSave(Some(Picked {
                    path: PathBuf::from(name),
                    bytes: Vec::new(),
                })),
                ctx,
            );
            return Ok(());
        };
        let sender = self.sender.clone();
        let repaint = ctx.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let picked = match wasm_bindgen_futures::JsFuture::from(promise).await {
                Ok(handle) => {
                    let file =
                        crate::browser_save::file_name(&handle).unwrap_or_else(|| name.clone());
                    let path = PathBuf::from(file);
                    crate::browser_save::keep(&path, &handle);
                    Some(Picked {
                        path,
                        bytes: Vec::new(),
                    })
                }
                Err(error) if crate::browser_save::cancelled(&error) => None,
                // Refused (not cancelled): save by downloading, as in other browsers.
                Err(_) => Some(Picked {
                    path: PathBuf::from(name.clone()),
                    bytes: Vec::new(),
                }),
            };
            let _ = sender.send(Event::PickedSave(picked));
            repaint.request_repaint();
        });
        self.running = self.running.saturating_add(1);
        Ok(())
    }

    /// Asks where to put an export, as Save does: in a browser with the File System Access
    /// API a save dialog, shown while the gesture is active, whose file the export writes
    /// once its bytes are ready; elsewhere, or when the browser refuses the dialog, the
    /// export downloads under the suggested name. A cancelled dialog exports nothing.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn pick_export_file(
        &mut self,
        format: crate::export::ExportFormat,
        name: String,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let download = |name: &str| {
            Some(Picked {
                path: PathBuf::from(name),
                bytes: Vec::new(),
            })
        };
        let Some(promise) = crate::browser_save::ask(&name, format.extension(), format.label())
        else {
            self.deliver(
                Event::PickedExport {
                    format,
                    picked: download(&name),
                },
                ctx,
            );
            return Ok(());
        };
        let sender = self.sender.clone();
        let repaint = ctx.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let picked = match wasm_bindgen_futures::JsFuture::from(promise).await {
                Ok(handle) => {
                    let file =
                        crate::browser_save::file_name(&handle).unwrap_or_else(|| name.clone());
                    // Kept under the name the export will write (the app adds a missing
                    // extension), so the export finds the file.
                    let path = crate::export::with_extension(PathBuf::from(file), format);
                    crate::browser_save::keep(&path, &handle);
                    Some(Picked {
                        path,
                        bytes: Vec::new(),
                    })
                }
                Err(error) if crate::browser_save::cancelled(&error) => None,
                // Refused (not cancelled): export by downloading, as in other browsers.
                Err(_) => download(&name),
            };
            let _ = sender.send(Event::PickedExport { format, picked });
            repaint.request_repaint();
        });
        self.running = self.running.saturating_add(1);
        Ok(())
    }
}
