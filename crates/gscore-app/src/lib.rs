//! The GuitarScore desktop application (egui/eframe): a thin shell that holds state and
//! delegates. Files are opened and saved in the background through `gscore-session`,
//! edited at a cursor through `gscore-edit` (keys go through the keymap), laid out by
//! `gscore-layout`, and the draw operations are painted with egui.

mod app;
pub(crate) use gscore_sound_state::base64;
#[cfg(target_arch = "wasm32")]
mod browser_save;
mod canvas;
pub use gscore_sound_state::chain_settings;
mod audio_input;
#[cfg(any(target_os = "windows", test))]
mod clipboard_keys;
#[cfg(not(target_arch = "wasm32"))]
mod desktop_entry;
mod document;
mod excerpt;
mod export;
#[cfg(not(target_arch = "wasm32"))]
mod file_types;
mod fonts;
mod hardware_loops;
mod keys;
#[cfg(not(target_arch = "wasm32"))]
pub mod logging;
mod playback;
mod plugins;
mod print;
pub use print::{PrintJob, PrintSystem, Printer, Sides};
mod recording_store;
mod rse_sound;
pub use app::InterfaceView;
pub use audio_input::AudioInputSettings;
pub use hardware_loops::{HardwareLoops, LoopChannelSettings, LoopState, LoopView};
mod settings;
mod settings_file;
#[cfg(target_arch = "wasm32")]
mod share_link;
#[cfg(not(target_arch = "wasm32"))]
mod single_window;
mod song_store;
#[cfg(not(target_arch = "wasm32"))]
pub mod startup;
mod state;
mod stem_plan;
mod tasks;
#[cfg(test)]
mod test_support;
mod tone_file;
mod tone_library;
#[cfg(not(target_arch = "wasm32"))]
pub mod tone_tool;
mod update;
#[cfg(target_arch = "wasm32")]
pub mod web;
// Used by the build script (`build.rs`); compiled here only for its tests.
#[cfg(test)]
mod windows_icon;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use std::time::{Instant, SystemTime, UNIX_EPOCH};
/// Clocks that also work in a browser: `std::time::Instant` and `SystemTime` panic on
/// `wasm32-unknown-unknown` ("time not implemented on this platform"); `web_time`'s use
/// `performance.now()` and `Date.now()` there. Never use the `std` ones in this crate.
#[cfg(target_arch = "wasm32")]
pub(crate) use web_time::{Instant, SystemTime, UNIX_EPOCH};
// Native uses `std::time::Instant`; the dependency is still declared for the wasm build.
#[cfg(not(target_arch = "wasm32"))]
use web_time as _;

#[cfg(any(target_os = "windows", target_os = "macos"))]
pub use app::desktop_video_player;
pub use app::video_page;
pub use app::{
    DesktopHost, DiffInfo, GuitarScoreApp, MergeInfo, PracticeChoice, VideoPlayer, VideoStatus,
};
pub use document::{Document, GridData};
pub use gscore_edit::Keymap;
#[cfg(target_arch = "wasm32")]
pub use playback::BROWSER_SOUNDFONT_NAME;
pub use playback::{
    BeatBlink, BeatLight, Heard, Output, Playback, SPEED_CHOICES, SPEED_RANGE, SpeedTrainer,
};
pub use settings::{
    DEFAULT_AUTOSAVE_SECONDS, FilePosition, FileScore, FileSelection, FretboardNotes,
    MAX_FILE_POSITIONS, MAX_OPEN_FILES, MAX_PINNED_RECENT_FILES, MAX_RECENT_FILES,
    MAX_SHAPE_PRESETS, MidiImported, NoteToolState, PresetTone, ReverbBus, Settings, ShapePreset,
    WindowState,
};
pub use settings_file::{SettingsStore, open as open_settings};
#[cfg(not(target_arch = "wasm32"))]
pub use single_window::Raise;
pub use state::{MeasureSelection, ScoreView, ThemeChoice, ViewState, ZOOM_RANGE};
pub use tasks::Tasks;

/// The app icon as a 256 px PNG (`packaging/guitarscore.svg` rendered): the window icon
/// and the picture in Help › About.
pub const APP_ICON: &[u8] = include_bytes!("../../../packaging/guitarscore.png");

/// The logo (the icon beside the name) on the start screen:
/// `packaging/guitarscore-logo-dark.svg` rendered with `rsvg-convert -h 128`.
pub(crate) const LOGO: &[u8] = include_bytes!("../../../packaging/guitarscore-logo-dark.png");

// The snapshot test and example render the app offscreen and save PNGs; this marks the
// test-only dependencies for the library test target's unused-dependency check.
#[cfg(test)]
use {egui_kittest as _, image as _};

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::path::Path;

    /// The `.rs` files below `dir`.
    fn sources(dir: &Path, found: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, found);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                found.push(path);
            }
        }
    }

    #[test]
    fn the_app_reads_the_time_only_through_the_browser_safe_clocks() {
        // `std::time::Instant::now()` and `SystemTime::now()` panic in the browser build;
        // the crate's own `Instant` and `SystemTime` (see above) work on both. The tone
        // tool runs on the desktop only.
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        sources(&src, &mut files);
        assert!(files.len() > 20, "the sources were found");
        for file in files {
            if file.ends_with("lib.rs")
                || file
                    .components()
                    .any(|part| part.as_os_str() == "tone_tool")
            {
                continue;
            }
            let text = std::fs::read_to_string(&file).unwrap();
            for (number, line) in text.lines().enumerate() {
                let code = line.split("//").next().unwrap_or_default();
                let std_clock = code.contains("std::time::")
                    && (code.contains("Instant") || code.contains("SystemTime"));
                assert!(
                    !std_clock,
                    "{}:{}: use crate::Instant or crate::SystemTime, which work in the browser",
                    file.display(),
                    number + 1
                );
            }
        }
    }
}
