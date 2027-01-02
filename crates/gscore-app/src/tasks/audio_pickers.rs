//! Choose tones, impulse responses, SoundFonts and audio folders.

use super::Tasks;
#[cfg(not(target_arch = "wasm32"))]
use super::{Event, Picked};

impl Tasks {
    /// Shows the dialog choosing a SoundFont for the synthesizer in the background.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pick_soundfont(&mut self, ctx: &egui::Context) -> Result<(), String> {
        let dialog = craft_dialogs::FileDialog::open()
            .title("Choose a SoundFont for the built-in synthesizer")
            .filter("SoundFont 2", &["sf2"]);
        self.ask(ctx, dialog, |paths| {
            Event::PickedSoundFont(paths.into_iter().next().map(Picked::from_path))
        })
    }

    /// Shows the dialog for an impulse response (a WAV file) for place `place` of `kind`'s
    /// chain, in the background.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pick_impulse(
        &mut self,
        track: usize,
        kind: gscore_play::StringKind,
        place: usize,
        part: Option<usize>,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let dialog = craft_dialogs::FileDialog::open()
            .title("Choose an impulse response (WAV)")
            .filter("WAV audio", &["wav"]);
        self.ask(ctx, dialog, move |paths| Event::PickedImpulse {
            track,
            kind,
            place,
            part,
            path: paths.into_iter().next(),
        })
    }

    /// Shows the save dialog for a tone file, suggesting `name`, and writes `bytes` there.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn export_tone(
        &mut self,
        name: String,
        bytes: Vec<u8>,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let extension = crate::tone_file::EXTENSION;
        let dialog = craft_dialogs::FileDialog::save()
            .title("Export the tone")
            .filter("GuitarScore tone (JSON)", &[extension])
            .file_name(format!("{name}.{extension}"));
        self.ask(ctx, dialog, move |paths| {
            let Some(path) = paths.into_iter().next() else {
                return Event::ExportedTone(None);
            };
            let path = if path
                .extension()
                .is_some_and(|given| given.eq_ignore_ascii_case(extension))
            {
                path
            } else {
                path.with_extension(extension)
            };
            Event::ExportedTone(Some(
                std::fs::write(&path, bytes)
                    .map(|()| path.clone())
                    .map_err(|error| format!("cannot write {}: {error}", path.display())),
            ))
        })
    }

    /// Shows the open dialog for a tone file and reads it.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn import_tone(&mut self, ctx: &egui::Context) -> Result<(), String> {
        let dialog = craft_dialogs::FileDialog::open()
            .title("Import a tone")
            .filter("GuitarScore tone (JSON)", &[crate::tone_file::EXTENSION]);
        self.ask(ctx, dialog, |paths| {
            let Some(path) = paths.into_iter().next() else {
                return Event::PickedTone(None);
            };
            let read = std::fs::metadata(&path)
                .map_err(|error| error.to_string())
                .and_then(|metadata| {
                    if metadata.len() > crate::tone_file::MAX_BYTES {
                        Err("the file is too large for a tone".to_owned())
                    } else {
                        std::fs::read(&path).map_err(|error| error.to_string())
                    }
                })
                .map_err(|error| format!("cannot read {}: {error}", path.display()));
            Event::PickedTone(Some(read))
        })
    }

    /// Tone files cannot be exported in the browser build yet.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn export_tone(
        &mut self,
        _name: String,
        _bytes: Vec<u8>,
        _ctx: &egui::Context,
    ) -> Result<(), String> {
        Err("exporting a tone is not available in the browser build yet".to_owned())
    }

    /// Tone files cannot be imported in the browser build yet.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn import_tone(&mut self, _ctx: &egui::Context) -> Result<(), String> {
        Err("importing a tone is not available in the browser build yet".to_owned())
    }

    /// Shows the folder dialog for one side of the batch converter (`input`: the folder
    /// to read; else the folder to write into).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pick_batch_folder(
        &mut self,
        input: bool,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let title = if input {
            "Choose the folder to convert"
        } else {
            "Choose the folder to write into"
        };
        let dialog = craft_dialogs::FileDialog::folder().title(title);
        self.ask(ctx, dialog, move |paths| Event::PickedBatchFolder {
            input,
            path: paths.into_iter().next(),
        })
    }

    /// Choosing a batch folder is not available in the browser build.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn pick_batch_folder(
        &mut self,
        _input: bool,
        _ctx: &egui::Context,
    ) -> Result<(), String> {
        Err("converting a folder is not available in the browser build yet".to_owned())
    }

    /// Shows the impulse response dialog for the mixer's reverb bus.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pick_bus_impulse(&mut self, ctx: &egui::Context) -> Result<(), String> {
        let dialog = craft_dialogs::FileDialog::open()
            .title("Choose a room's impulse response (WAV)")
            .filter("WAV audio", &["wav"]);
        self.ask(ctx, dialog, |paths| {
            Event::PickedBusImpulse(paths.into_iter().next())
        })
    }

    /// The reverb bus's impulse response cannot be chosen in the browser build yet.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn pick_bus_impulse(&mut self, _ctx: &egui::Context) -> Result<(), String> {
        Err("loading impulse responses is not available in the browser build yet".to_owned())
    }

    /// Shows the impulse response dialog for place `place` of the chain `of`.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pick_mix_impulse(
        &mut self,
        of: crate::app::MixChain,
        place: usize,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let dialog = craft_dialogs::FileDialog::open()
            .title("Choose an impulse response (WAV)")
            .filter("WAV audio", &["wav"]);
        self.ask(ctx, dialog, move |paths| Event::PickedMixImpulse {
            of,
            place,
            path: paths.into_iter().next(),
        })
    }

    /// Such an impulse response cannot be chosen in the browser build yet.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn pick_mix_impulse(
        &mut self,
        _of: crate::app::MixChain,
        _place: usize,
        _ctx: &egui::Context,
    ) -> Result<(), String> {
        Err("loading impulse responses is not available in the browser build yet".to_owned())
    }

    /// Choosing an impulse response is not available in the browser build yet.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn pick_impulse(
        &mut self,
        _track: usize,
        _kind: gscore_play::StringKind,
        _place: usize,
        _part: Option<usize>,
        _ctx: &egui::Context,
    ) -> Result<(), String> {
        Err("loading impulse responses is not available in the browser build yet".to_owned())
    }

    /// Asks for a folder to write the stems of `song` (one WAV per track and per bus) into,
    /// in the background.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pick_stems_folder(&mut self, ctx: &egui::Context) -> Result<(), String> {
        let dialog = craft_dialogs::FileDialog::folder().title("Export stems into");
        self.ask(ctx, dialog, |paths| {
            Event::PickedStemsFolder(paths.into_iter().next())
        })
    }

    /// The stems folder cannot be chosen in the browser build yet.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn pick_stems_folder(&mut self, _ctx: &egui::Context) -> Result<(), String> {
        Err("exporting audio is not available in the browser build yet".to_owned())
    }

    /// Asks for a folder to look for plugins in (Settings › Audio I/O).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pick_plugin_folder(&mut self, ctx: &egui::Context) -> Result<(), String> {
        let dialog = craft_dialogs::FileDialog::folder().title("Add a plugin folder");
        self.ask(ctx, dialog, |paths| {
            Event::PickedPluginFolder(paths.into_iter().next())
        })
    }
}
