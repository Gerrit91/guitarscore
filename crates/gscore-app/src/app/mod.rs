//! The application: menus, toolbar, the page with the edit cursor, and the status bar. It
//! holds state and delegates: opening and saving to [`Tasks`], editing to the document's
//! [`gscore_edit::TabEditor`], layout to [`Document`], painting to the canvas.
//!
//! Split by job: `bars` (menus, toolbar, status), `page` (the page view, cursor and
//! clicks), `editing` (keys and actions), `files` (open, save, unsaved changes).

mod about;
mod alert;
mod amp_knobs;
mod autosave;
mod bar_drag;
mod bar_lengths;
mod bar_preview;
mod bars;
mod batch_convert;
mod beat_text_editor;
mod block_icons;
mod change_table;
mod chord_editor;
mod chorus_bus_window;
mod circle_of_fifths;
mod compare;
mod compressor_bus_window;
#[cfg(not(target_arch = "wasm32"))]
mod control;
mod delay_knobs;
mod design;
#[cfg(not(target_arch = "wasm32"))]
mod desktop_menu;
mod diff;
mod direction_picker;
mod edit_dynamics;
mod edit_effects;
mod edit_palette;
mod edit_staff;
mod edit_staff_dialogs;
mod editing;
#[cfg(test)]
mod editing_workflow;
mod eq_editor;
mod file_position;
mod files;
mod ghost;
mod grace_editor;
mod grid;
mod harmonic_diagram;
mod harmonic_editor;
mod history;
mod host;
mod icons;
mod input_level;
mod instrument;
mod instruments;
mod key_order;
mod logs;
mod lyrics_editor;
mod master_chain_window;
mod media;
#[cfg(test)]
mod media_workflow;
#[cfg(test)]
mod multi_cursor_tests;
#[cfg(test)]
mod random_use;
mod save_close;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod sound_workflow;
pub(crate) use files::with_song_state;
pub(crate) use media::Heard;
pub(crate) use media::MediaState;
#[cfg(not(target_arch = "wasm32"))]
mod live_input;
#[cfg(target_arch = "wasm32")]
#[path = "live_input_web.rs"]
mod live_input;
mod media_follow;
mod media_gp8;
pub(crate) use master_chain_window::MixChain;
pub(crate) use media_gp8::ToEmbed;
mod media_link;
mod media_marks;
mod media_recording;
mod media_strip;
mod media_video;
mod media_video_sync;
mod merge;
mod messages;
mod metronome;
mod midi_import;
#[cfg(not(target_arch = "wasm32"))]
mod midi_input;
#[cfg(not(target_arch = "wasm32"))]
mod midi_lights;
mod midi_messages;
mod music_font_picker;
mod new_song;
mod note_tools;
mod page;
mod page_lines;
mod page_menu;
mod page_zoom;
mod paged_menu;
mod palm_mutes;
mod paste;
mod plugin_list;
mod plugin_view;
mod practice;
mod refinger;
mod send_block;
pub use send_block::InterfaceView;
mod pitch_knobs;
mod share_dialog;
mod share_song;
mod share_targets;
pub mod video_page;
mod video_placement;
mod video_player;
mod wah_knobs;
#[cfg(any(target_os = "windows", target_os = "macos"))]
mod webview_video;
pub use practice::PracticeChoice;
mod command_palette;
mod command_search;
mod command_values;
mod command_windows;
mod count_in;
mod layout_arranger;
mod print_dialog;
mod recent;
mod recovery;
mod reverb_bus_window;
mod score_view;
mod score_views_dialog;
mod settings_page;
mod settings_window;
mod shape_editor;
mod shortcuts;
mod side_by_side;
#[cfg(not(target_arch = "wasm32"))]
mod song_loudness;
mod song_state;
mod sound_automation;
mod sound_chain;
mod spectrum;
mod spectrum_plot;
#[cfg(test)]
mod staff_entry_tests;
mod staff_pickers;
mod staff_widgets;
mod stems_window;
mod string_kinds;
mod string_sound;
mod style;
mod swatches;
mod tab;
mod tab_bar;
mod table;
mod templates;
mod tile_faces;
mod tiles;
mod title_bar;
mod tone_hover;
mod tone_picker;
mod toolbar;
mod track_colors;
mod track_engine;
mod track_label;
mod track_panel;
mod track_window;
mod transpose;
mod tuner;
mod tuplet_dialog;
mod updates;
mod value_marks;
mod vector_icon;
mod voices;
#[cfg(target_arch = "wasm32")]
mod wake_lock;
#[cfg(target_arch = "wasm32")]
mod web_rescue;
mod written_pitch;

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;

use gscore_edit::Keymap;
use gscore_layout::{Fonts, LayoutOptions};
use gscore_session::FoundSession;

use crate::document::Document;
use crate::keys::KeyReader;
use crate::playback::{Output, Playback};
use crate::settings::{FilePosition, Settings, WindowState};
use crate::state::{ThemeChoice, ViewState};
use crate::tasks::Tasks;
use tab::Tab;

pub use diff::DiffInfo;
pub use host::DesktopHost;
pub use merge::MergeInfo;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use song_loudness::{Loudness, gain_for as loudness_gain_for};
pub use video_player::{VideoPlayer, VideoStatus};
#[cfg(any(target_os = "windows", target_os = "macos"))]
pub use webview_video::desktop_video_player;

/// A diff requested at startup: two files and their optional labels.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))] // desktop only (file paths)
#[derive(Debug, Clone)]
pub(crate) struct DiffRequest {
    pub(crate) old: PathBuf,
    pub(crate) new: PathBuf,
    pub(crate) labels: Option<(String, String)>,
}

/// A merge requested at startup (`--merge` or `--merge-tool`).
#[cfg_attr(target_arch = "wasm32", allow(dead_code))] // desktop only (file paths)
#[derive(Debug, Clone)]
pub(crate) struct MergeRequest {
    pub(crate) base: PathBuf,
    pub(crate) mine: PathBuf,
    pub(crate) theirs: PathBuf,
    pub(crate) output: PathBuf,
}

/// Requests from the command line that open a special read-only tab at startup.
#[derive(Debug, Clone, Default)]
pub(crate) struct StartupRequests {
    pub(crate) diff: Option<DiffRequest>,
    pub(crate) merge: Option<MergeRequest>,
}

/// The GuitarScore application.
#[derive(Debug)]
pub struct GuitarScoreApp {
    view: ViewState,
    fonts: Result<Fonts, String>,
    options: LayoutOptions,
    /// The open documents, one per tab, and the active tab's index.
    tabs: Vec<Tab>,
    active: usize,
    tasks: Tasks,
    /// The app window's native id (an X11 window or a Win32 `HWND`), which plugin editors
    /// are kept above; `None` where there is none to give (a Wayland window, tests).
    native_window: Option<u64>,
    /// A plugin editor asked for before its plugin ran: opened once it runs.
    pending_editor: Option<sound_chain::PendingEditor>,
    /// The undo step the last plugin settings report went into, and whether the one being
    /// taken now continues it (see [`Self::take_plugin_states`]).
    plugin_state_step: Option<plugin_view::PluginStateStep>,
    plugin_state_merge: bool,
    /// When the plugins with an open editor were last asked for their settings for the
    /// autosave (see [`Self::ask_plugin_states_for_autosave`]).
    plugin_states_asked: Option<crate::Instant>,
    /// A message for the user (an error or a warning), taken into the bell's messages
    /// (`messages.rs`) as an alert at the next look; the list opens for it.
    notice: Option<String>,
    /// The messages behind the toolbar's bell.
    inbox: messages::Inbox,
    /// A linked YouTube video's window and its link dialog.
    video: media_video::VideoView,
    /// Page Up (-1) or Page Down (1) pressed: the score scrolls by one view next frame.
    page_scroll: Option<f32>,
    /// A short confirmation (saved, ...) in the status bar.
    status: Option<String>,
    /// The theme applied to egui's own widgets, to apply a change once.
    applied_theme: Option<(ThemeChoice, bool)>,
    /// The desktop's light or dark preference through the XDG Settings portal (Linux and
    /// the BSDs; `None` elsewhere, where the window system reports it to egui).
    #[cfg(not(target_arch = "wasm32"))]
    appearance: SystemAppearance,
    /// The interface size applied to egui, to apply a change once.
    applied_interface_zoom: Option<f32>,
    /// The window title last sent, to send a change once.
    applied_title: String,
    playback: Playback,
    /// The MIDI input notes are entered from (M23).
    #[cfg(not(target_arch = "wasm32"))]
    midi_inputs: midi_input::MidiInputs,
    #[cfg(not(target_arch = "wasm32"))]
    midi_lights: midi_lights::MidiLights,
    /// The audio input shared by the tuner and the monitor (M28; a browser: the tuner's
    /// microphone).
    live_input: live_input::LiveInput,
    /// The automation channel (M26), while `--control` asked for one.
    #[cfg(not(target_arch = "wasm32"))]
    control: Option<control::Control>,
    /// Takes the files of later starts, if this window is the one they go to.
    #[cfg(not(target_arch = "wasm32"))]
    later_starts: Option<crate::single_window::Listener>,
    keymap: Keymap,
    keys: KeyReader,
    /// A typed fret (or step-entry beat) held back until no second digit can change it.
    deferred_audition: Option<editing::DeferredAudition>,
    /// The played bar the last bar key went to, and when.
    bar_step: Option<(crate::Instant, usize)>,
    /// A question for the user (unsaved changes, a lossy save), shown as a window.
    dialog: Option<files::Dialog>,
    save_close: save_close::SaveClose,
    /// Auto save's clocks, and whether the running save is its own.
    auto_saving: autosave::AutoSave,
    /// The id number the next tab gets.
    next_tab_id: u64,
    /// The exit work ran (see [`Self::shutdown`]).
    exited: bool,
    /// The copies of unsaved songs handed to the page, for its crash screen.
    #[cfg(target_arch = "wasm32")]
    rescue: web_rescue::Rescue,
    /// The practice view for phones and tablets (M25).
    practice: practice::PracticeState,
    /// Which side panels were shown last frame (edit palette, track panel): on a narrow
    /// window the one just opened wins.
    seen_panels: (bool, bool),
    /// Where documents' recovery journals go; `None` keeps no journal.
    recovery_dir: Option<PathBuf>,
    /// Whether the recovery directory was searched for crashed documents yet.
    recovery_searched: bool,
    /// Crashed documents still to ask about.
    recoverable: Vec<FoundSession>,
    /// The shortcut editor, while it is open.
    shortcuts: Option<shortcuts::ShortcutPanel>,
    command_palette: Option<command_palette::Palette>,
    /// The edit history, while it is open.
    history: Option<history::HistoryPanel>,
    /// The score views dialog, when it is open.
    score_views: Option<score_views_dialog::ScoreViewsDialog>,
    /// The new-song dialog, while it is open.
    new_song_dialog: Option<new_song::NewSongDialog>,
    /// Where the templates for new songs are; `None`: none are kept (browser, tests).
    templates_folder: Option<PathBuf>,
    /// The open "Save as template" window.
    save_template: Option<templates::SaveTemplate>,
    /// The MIDI files to ask about, the first one's import window shown.
    midi_imports: VecDeque<midi_import::MidiImportWindow>,
    /// The tabs from last time that are still to open: a MIDI file among them comes back
    /// without its import window.
    restoring: Vec<PathBuf>,
    /// The Share Link window (a link made, or one to open).
    share_dialog: Option<share_dialog::ShareDialog>,
    /// The add-sync-marker dialogue, while it is open.
    sync_marker_dialog: Option<media_strip::SyncMarkerDialog>,
    /// The "paste before or after" dialog, while it is open.
    paste_around: Option<paste::PasteAround>,
    /// The empty workspace's recent songs, search and preview.
    recent: recent::RecentFiles,
    /// Files still to open when the tabs from last time are being restored.
    pending_opens: VecDeque<PathBuf>,
    /// The file that was active when the tabs were saved, to select after restoring them.
    startup_active: Option<PathBuf>,
    /// The settings window, while it is open.
    settings_window: Option<settings_window::SettingsWindow>,
    /// The About window, while it is open.
    about: Option<about::AboutWindow>,
    /// Tools › Convert files…, while it is open.
    batch_convert: Option<batch_convert::BatchConvertWindow>,
    /// The id number the next batch conversion job gets.
    next_batch_convert: u64,
    /// The application-log window, while it is open.
    logs: Option<logs::LogsWindow>,
    /// The tuner window, while it is open.
    tuner: Option<tuner::TunerState>,
    /// The note tools (fretboard, keyboard, drum map): which are open, and where.
    note_tools: note_tools::NoteTools,
    /// The system printing goes to, and the print window while it is open.
    print_system: std::sync::Arc<dyn crate::print::PrintSystem>,
    print_dialog: Option<print_dialog::PrintDialog>,
    /// How many print windows were opened, to know which one an answer is for.
    print_dialogs: u64,
    /// The transpose window, while it is open.
    transpose: Option<transpose::TransposeWindow>,
    /// Tools › Palm mutes…, while it is open.
    palm_mutes: Option<palm_mutes::PalmMuteWindow>,
    /// The Bar lengths window, while it is open.
    bar_lengths: Option<bar_lengths::BarLengthsWindow>,
    /// The stem export window, while it is open.
    stems: Option<stems_window::StemsWindow>,
    /// Tools › Track colors…
    track_colors: Option<track_colors::TrackColorsWindow>,
    /// The Fingering window, while it is open.
    refinger: Option<refinger::FingeringWindow>,
    /// A drum kit's room window, while it is open.
    /// The Sound chain window, while it is open.
    sound_chain: Option<sound_chain::SoundChainWindow>,
    /// The Sound automation window (key A), if it is open.
    sound_automation: Option<sound_automation::SoundAutomationWindow>,
    /// The window listing every found plugin (M24), while it is open.
    plugin_list: bool,
    /// Where that window is.
    plugin_list_pos: Option<egui::Pos2>,
    /// A block or chain copied in a chain board, for pasting into a track, a drum part or
    /// the master (kept while the app runs).
    sound_clipboard: Option<sound_chain::SoundClip>,
    /// What was last copied or cut in any open song, and the tab whose editor holds it as
    /// it is now: each tab's editor has a clipboard of its own, so the shown tab takes this
    /// one over ([`GuitarScoreApp::share_clipboard`]) and a copy in one song pastes in
    /// another.
    copied: Option<(gscore_edit::Clipboard, tab::TabId)>,
    /// While the Sound chain window's A/B is on: the track and what it plays instead of its
    /// own tone, as the window found it: that tone, or `None` when the track had no tone of
    /// its own then (it plays its built-in one, as playback gives it). Only what is heard
    /// changes.
    compare_tone: Option<(usize, Option<crate::chain_settings::Tone>)>,
    /// The tone in a list the pointer is on, heard while the song plays.
    tone_hover: tone_hover::ToneHover,
    /// The reverb bus's window, while it is open.
    reverb_bus_window: Option<reverb_bus_window::ReverbBusWindow>,
    /// The mixer's compressor bus window, while it is open.
    compressor_bus_window: Option<compressor_bus_window::CompressorBusWindow>,
    /// The mixer's chorus bus window, while it is open.
    chorus_bus_window: Option<chorus_bus_window::ChorusBusWindow>,
    /// The master's sound chain window, while it is open.
    master_chain_window: Option<master_chain_window::MasterChainWindow>,
    /// The window of the recording's effects, while it is open.
    recording_chain_window: Option<master_chain_window::MasterChainWindow>,
    /// What the app remembers between runs.
    settings: Settings,
    /// The settings file (`config.toml`; in a browser, its storage), saved shortly after
    /// a change and on exit. In memory only when the app was made without one (tests).
    settings_store: crate::SettingsStore,
    /// Panel sizes, as last drawn, for the next run.
    panel_sizes: PanelSizes,
    /// The window's last position and size.
    last_window: Option<WindowState>,
    /// Keeps keys in order around a Tab.
    key_order: key_order::KeyOrder,
    /// Whether the primary pointer button is held this frame: a change of a song's sound
    /// (a knob, a slider) continues the undo step before it only while it is, and a new
    /// press starts a new one.
    pointer_held: bool,
    /// Set while an action that completes the undo step before it runs (a double click's
    /// fader reset): a sound change then counts as continuing, even with no pointer down.
    join_next: bool,
    /// The undo entry the click before the last press began, when that click changed
    /// something: a double click's reset completes it (see `GridAction::JoinPrevious`).
    join_target: Option<u64>,
    /// The last undo entry when the pointer was last pressed, to tell whether the click
    /// before it began an entry of its own.
    press_entry_before: Option<u64>,
    /// When the pointer was last pressed, so the app knows a press is the second click of
    /// a double click (as the faders do).
    press_time: Option<f64>,
    /// The tab and editor revision whose sound state playback was last given, so an
    /// unchanged song is not handed over again every frame.
    sound_synced: Option<(tab::TabId, u64, u8)>,
    /// The open song's linked recording as playback was given it (M27).
    recording: media_recording::RecordingLink,
    /// The browser's SoundFont state last written to the page (`loaded` or `error: …`).
    #[cfg(target_arch = "wasm32")]
    browser_sound: Option<String>,
    /// The update check: the desktop asks on its own once a day; the browser only when the
    /// user does (it always serves the latest build).
    updates: updates::Updates,
    #[cfg(not(target_arch = "wasm32"))]
    desktop_menu: desktop_menu::DesktopMenu,
    /// Every open song's measured loudness, and the gain it plays with.
    #[cfg(not(target_arch = "wasm32"))]
    loudness: song_loudness::SongLoudness,
}

/// The remembered grid height applies only to the track count it was dragged for: a song
/// with another count opens at its fitting height, so one song's tall grid does not make
/// the next song's panel too large. A height without a track count (an old setting) is not
/// used until the user drags a panel again.
fn chosen_grid_height(
    chosen: Option<f32>,
    chosen_tracks: Option<usize>,
    tracks: usize,
) -> Option<f32> {
    chosen.filter(|_| chosen_tracks == Some(tracks))
}

/// A side panel's width: the remembered one (or `default`), in 200..`room`, whatever a
/// stored - or hand-edited - value says.
/// The context-data key of the synthetic-input fence (M26): set while a frame runs input
/// that came from the control channel.
const SYNTHETIC_INPUT: &str = "gscore-synthetic-input";

/// Marks whether the frame now running handles synthetic input from the control channel.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
fn set_synthetic_input(ctx: &egui::Context, synthetic: bool) {
    ctx.data_mut(|data| data.insert_temp(egui::Id::unique(SYNTHETIC_INPUT), synthetic));
}

/// Puts `text` on the system clipboard, unless the frame handles synthetic input: an agent's
/// Ctrl+C must not replace what the person copied (craft-platform's clipboard fence). The
/// app's own clipboard still takes the copy, so a synthetic paste after it works.
fn copy_text(ctx: &egui::Context, text: String) {
    let synthetic = ctx.data(|data| data.get_temp::<bool>(egui::Id::unique(SYNTHETIC_INPUT)));
    if synthetic != Some(true) {
        ctx.copy_text(text);
    }
}

fn panel_width(stored: Option<f32>, default: f32, room: f32) -> f32 {
    let room = room.max(200.0);
    match stored {
        Some(width) if width.is_finite() => width.clamp(200.0, room),
        _ => default.clamp(200.0, room),
    }
}

/// Below this window width only one side panel is shown at a time.
const ONE_SIDE_PANEL_BELOW: f32 = 900.0;

/// The side panels to show (edit palette, track panel) when `shown` are asked for and
/// `seen` were shown last frame. On a `narrow` window only one: the one just opened, or
/// the edit palette when both were asked for at once (at the start).
fn one_side_panel(narrow: bool, shown: (bool, bool), seen: (bool, bool)) -> (bool, bool) {
    if !narrow || !(shown.0 && shown.1) {
        return shown;
    }
    if seen == (true, false) {
        (false, true)
    } else {
        (true, false)
    }
}

/// Panel sizes the app remembers: the song grid's height and the track panel's width.
#[derive(Debug, Clone, Copy, Default)]
struct PanelSizes {
    grid: Option<f32>,
    grid_tracks: Option<usize>,
    mixer: Option<f32>,
    strip: Option<f32>,
    track_panel: Option<f32>,
    edit_panel: Option<f32>,
}

/// The least height the score keeps when the grid (or mixer) panel and the sync strip
/// share a short window with it.
const SCORE_MIN_HEIGHT: f32 = 110.0;
/// The least the sync strip shrinks to for a short window: its tool row and a lane.
const STRIP_MIN_HEIGHT: f32 = 60.0;

impl GuitarScoreApp {
    /// A new app with the built-in keymap; opens `file` in the background if given.
    pub fn new(ctx: &egui::Context, file: Option<PathBuf>) -> Self {
        GuitarScoreApp::with_keymap(ctx, file, Keymap::default())
    }

    /// A new app using `keymap`; opens `file` in the background if given.
    pub fn with_keymap(ctx: &egui::Context, file: Option<PathBuf>, keymap: Keymap) -> Self {
        GuitarScoreApp::with_options(ctx, file, keymap, None)
    }

    /// A new app using `keymap`, journaling edits in `recovery_dir` (and offering, at the
    /// start, to recover what a crash left there); opens `file` in the background if
    /// given.
    pub fn with_options(
        ctx: &egui::Context,
        file: Option<PathBuf>,
        keymap: Keymap,
        recovery_dir: Option<PathBuf>,
    ) -> Self {
        GuitarScoreApp::with_settings(ctx, file, keymap, recovery_dir, Settings::default(), None)
    }

    /// A new app with the user's `settings` (theme, zoom, panels, recent files, autosave),
    /// kept in `settings_store` (`None`: in memory only); opens `file` in the background if
    /// given.
    pub fn with_settings(
        ctx: &egui::Context,
        file: Option<PathBuf>,
        keymap: Keymap,
        recovery_dir: Option<PathBuf>,
        settings: Settings,
        settings_store: Option<crate::SettingsStore>,
    ) -> Self {
        Self::with_settings_inner(
            ctx,
            file,
            StartupRequests::default(),
            keymap,
            recovery_dir,
            settings,
            settings_store,
        )
    }

    /// Like [`Self::with_settings`], and with a diff or merge requested on the command
    /// line instead of restoring the tabs from last time.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))] // desktop only (file paths)
    pub(crate) fn with_settings_and_diff(
        ctx: &egui::Context,
        file: Option<PathBuf>,
        requests: StartupRequests,
        keymap: Keymap,
        recovery_dir: Option<PathBuf>,
        settings: Settings,
        settings_store: Option<crate::SettingsStore>,
    ) -> Self {
        Self::with_settings_inner(
            ctx,
            file,
            requests,
            keymap,
            recovery_dir,
            settings,
            settings_store,
        )
    }

    fn with_settings_inner(
        ctx: &egui::Context,
        file: Option<PathBuf>,
        requests: StartupRequests,
        keymap: Keymap,
        recovery_dir: Option<PathBuf>,
        mut settings: Settings,
        settings_store: Option<crate::SettingsStore>,
    ) -> Self {
        let diff = requests.diff;
        let merge = requests.merge;
        let settings_store = settings_store.unwrap_or_else(crate::settings_file::in_memory);
        crate::fonts::install(ctx);
        style::install(ctx);
        // egui's own Ctrl+-/Ctrl+=/Ctrl+0 zoom the whole interface, and part of them reached
        // it past the score's zoom keys. The app handles both: Ctrl zooms the score,
        // Ctrl+Shift the interface (`interface_zoom_keys`).
        ctx.options_mut(|options| options.zoom_with_keyboard = false);
        settings.sanitize();
        // What to open at startup: a file from the command line, or the tabs that were open
        // last time (each skipped if it is no longer there).
        let asked_for = file.is_some();
        let (startup_files, startup_active): (Vec<PathBuf>, Option<PathBuf>) =
            if let Some(file) = file {
                (vec![file], None)
            } else if diff.is_some() || merge.is_some() {
                (Vec::new(), None)
            } else if settings.reopen_last_file {
                let mut files = settings.open_files.clone();
                // Settings written by an older version only know the last file.
                if files.is_empty() {
                    files.extend(settings.last_file.clone());
                }
                files.retain(|path| path.is_file());
                (files, settings.active_file.clone())
            } else {
                (Vec::new(), None)
            };
        let mut view = ViewState::default();
        settings.apply_to_view(&mut view);
        let last_window = settings.window;
        let panel_sizes = PanelSizes {
            grid: settings.grid_height_chosen,
            grid_tracks: settings.grid_height_tracks,
            mixer: settings.mixer_height_chosen,
            strip: settings.sync_strip_height_chosen,
            track_panel: settings.track_panel_width,
            edit_panel: settings.edit_panel_width,
        };
        let music_font = view.music_font;
        let mut app = GuitarScoreApp {
            view,
            fonts: Fonts::with_music(music_font).map_err(|e| e.to_string()),
            options: LayoutOptions::default(),
            tabs: Vec::new(),
            active: 0,
            tasks: Tasks::default(),
            native_window: None,
            pending_editor: None,
            plugin_state_step: None,
            plugin_state_merge: false,
            plugin_states_asked: None,
            notice: None,
            page_scroll: None,
            inbox: messages::Inbox::default(),
            video: media_video::VideoView::default(),
            status: None,
            applied_theme: None,
            #[cfg(not(target_arch = "wasm32"))]
            appearance: SystemAppearance(None),
            applied_interface_zoom: None,
            applied_title: String::new(),
            playback: Playback::default(),
            #[cfg(not(target_arch = "wasm32"))]
            midi_inputs: midi_input::MidiInputs::default(),
            #[cfg(not(target_arch = "wasm32"))]
            midi_lights: midi_lights::MidiLights::default(),
            live_input: live_input::LiveInput::default(),
            #[cfg(not(target_arch = "wasm32"))]
            control: None,
            #[cfg(not(target_arch = "wasm32"))]
            later_starts: None,
            keymap,
            keys: KeyReader::default(),
            deferred_audition: None,
            bar_step: None,
            dialog: None,
            save_close: save_close::SaveClose::default(),
            auto_saving: autosave::AutoSave::default(),
            next_tab_id: 0,
            #[cfg(target_arch = "wasm32")]
            rescue: web_rescue::Rescue::default(),
            practice: practice::PracticeState::default(),
            seen_panels: (false, false),
            exited: false,
            recovery_dir,
            recovery_searched: false,
            recoverable: Vec::new(),
            shortcuts: None,
            command_palette: None,
            history: None,
            score_views: None,
            new_song_dialog: None,
            templates_folder: None,
            save_template: None,
            midi_imports: VecDeque::new(),
            restoring: Vec::new(),
            share_dialog: None,
            sync_marker_dialog: None,
            paste_around: None,
            recent: recent::RecentFiles::default(),
            pending_opens: VecDeque::new(),
            startup_active: None,
            settings_window: None,
            about: None,
            batch_convert: None,
            next_batch_convert: 0,
            logs: None,
            tuner: None,
            note_tools: note_tools::NoteTools::from_settings(&settings.note_tools),
            print_system: crate::print::system(),
            print_dialog: None,
            print_dialogs: 0,
            transpose: None,
            palm_mutes: None,
            bar_lengths: None,
            stems: None,
            track_colors: None,
            refinger: None,
            sound_chain: None,
            sound_automation: None,
            plugin_list: false,
            plugin_list_pos: None,
            sound_clipboard: None,
            copied: None,
            compare_tone: None,
            reverb_bus_window: None,
            compressor_bus_window: None,
            chorus_bus_window: None,
            master_chain_window: None,
            recording_chain_window: None,
            settings,
            settings_store,
            panel_sizes,
            last_window,
            key_order: key_order::KeyOrder::default(),
            pointer_held: false,
            join_next: false,
            join_target: None,
            press_entry_before: None,
            press_time: None,
            sound_synced: None,
            tone_hover: tone_hover::ToneHover::default(),
            recording: media_recording::RecordingLink::default(),
            #[cfg(target_arch = "wasm32")]
            browser_sound: None,
            updates: updates::Updates::default(),
            #[cfg(not(target_arch = "wasm32"))]
            desktop_menu: desktop_menu::DesktopMenu::default(),
            #[cfg(not(target_arch = "wasm32"))]
            loudness: song_loudness::SongLoudness::default(),
        };
        app.playback
            .store_metronome_volume(app.settings.metronome_volume);
        app.playback.store_click_sound(
            gscore_play::ClickSound::from_id(&app.settings.click_sound).unwrap_or_default(),
        );
        app.playback
            .store_modelled_guitars(app.settings.modelled_guitars);
        app.playback
            .plugins()
            .set_folders(app.settings.plugin_folders.clone());
        app.playback
            .plugins()
            .set_blocked(app.settings.blocked_plugin_libraries.clone());
        app.playback.plugins().set_enabled(app.settings.plugins);
        app.tasks.set_last_dir(app.settings.last_dialog_dir.clone());
        app.playback.set_sample_rate(app.settings.sample_rate);
        app.playback
            .set_output_device(app.settings.output_device.clone());
        #[cfg(not(target_arch = "wasm32"))]
        app.playback
            .set_hardware_loops(&app.settings.hardware_loops);
        app.playback.store_string_sounds(app.settings.string_sounds);
        app.playback
            .store_string_chains(app.settings.string_chains.clone());
        app.playback
            .store_string_presets(app.settings.string_presets.clone());
        app.playback
            .store_drum_parts(app.settings.drum_parts.clone());
        app.playback
            .store_reverb_bus(app.settings.reverb_bus.clone());
        app.playback
            .store_compressor_bus(app.settings.compressor_bus.clone());
        app.playback
            .store_chorus_bus(app.settings.chorus_bus.clone());
        app.playback
            .store_master_chain(app.settings.master_chain.clone());
        app.playback
            .store_switches(app.settings.metronome, app.settings.count_in);
        app.playback.set_count_in_kind(app.settings.count_in_kind());
        app.playback.set_count_in_loops(app.settings.count_in_loops);
        let _ = app.playback.set_speed(app.settings.playback_speed);
        app.playback.set_trainer(crate::playback::SpeedTrainer {
            enabled: app.settings.speed_trainer_enabled,
            every: app.settings.speed_trainer_every,
            step: app.settings.speed_trainer_step,
            target: app.settings.speed_trainer_target,
        });
        if asked_for {
            app.open_first(startup_files, startup_active, ctx);
        } else {
            app.restore_tabs(startup_files, startup_active, ctx);
        }
        // The command line's diff and merge (a browser has none: its files are not paths).
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(diff) = diff {
                app.open_diff(diff.old, diff.new, diff.labels, ctx);
            }
            if let Some(merge) = merge {
                app.open_merge(merge.base, merge.mine, merge.theirs, merge.output, ctx);
            }
        }
        #[cfg(target_arch = "wasm32")]
        let _ = (diff, merge);
        app
    }

    /// The state to keep in a song's notes: each track's sound settings that are not at
    /// their defaults. A track plays its song's tone, else its program's default; the
    /// song gets the tone it actually plays whenever that is not the default.
    fn song_state(&self, tab: &Tab) -> Option<song_state::SongState> {
        let song = tab.document.song();
        let tracks: Vec<song_state::TrackState> = (0..song.track_count())
            .filter_map(|index| {
                let mut sound = tab.track_sound(index);
                if let Some(player) = self.track_player_in(tab, index) {
                    // What plays it: SoundFont is the built-in default; anything else
                    // must travel with the song.
                    if sound.engine.is_none() && player.engine != player.default {
                        sound.engine = Some(song_state::SoundEngine::of(player.engine));
                    }
                    // The tone it plays: the song's own or its program's default. Only the
                    // last needs no entry.
                    let kind = match player.engine {
                        gscore_play::TrackEngine::Modelled(kind) => Some(kind),
                        gscore_play::TrackEngine::SoundFont
                        | gscore_play::TrackEngine::MidiOut
                        | gscore_play::TrackEngine::Plugin => player.preset_kind,
                    };
                    if sound.tone.is_none()
                        && let Some(kind) = kind
                    {
                        let tone = self.track_tone_in(tab, index, kind);
                        if tone
                            != self
                                .playback
                                .track_default_tone(index, player.program, kind)
                        {
                            sound.tone =
                                Some(crate::settings::PresetTone::of(player.program, &tone));
                        }
                    }
                    if player.engine == gscore_play::TrackEngine::MidiOut
                        && sound.midi_out.is_none()
                    {
                        sound.midi_out = Some(player.midi_out);
                    }
                }
                let selected = tab.selected_sound(index);
                let mut all = tab.track_sounds(index);
                all.set_sound(selected, &sound);
                (!all.is_default()).then(|| song_state::TrackState {
                    track: index,
                    identity: song_state::TrackIdentity::of(song, index),
                    sound: all,
                })
            })
            .collect();
        let state = song_state::SongState::new(
            tracks,
            tab.sound().buses.clone(),
            song_state::ViewState::of_song(song),
            song.media_state().map(str::to_owned),
        );
        let moved = gscore_sound_state::moved::MovedState::of_song(song);
        let state = song_state::SongState::with_moved(state, moved);
        let lines = gscore_sound_state::lines::LinesState::of_song(song);
        let state = song_state::SongState::with_lines(state, lines);
        let midi = gscore_sound_state::midi::MidiState::of_song(song);
        song_state::SongState::with_midi(state, midi)
    }

    /// Installs the window backend's video player (`None`: this host has no web view, so
    /// the Video window says so and the recording or the song's tracks are heard). The
    /// browser installs its page player when the app is built; the GTK host installs its
    /// WebKitGTK view here, right after [`GuitarScoreApp::with_settings`].
    pub fn set_video_player(&mut self, player: Option<Box<dyn VideoPlayer>>) {
        self.video.player = player;
    }

    /// Prints through `system` instead of this computer's own print system (tests, which
    /// must never reach a real printer).
    pub fn set_print_system(&mut self, system: std::sync::Arc<dyn crate::print::PrintSystem>) {
        self.print_system = system;
    }

    /// The settings as they are now (including the view and window state).
    pub fn settings(&self) -> Settings {
        let mut settings = self.settings.clone();
        settings.update_from_view(&self.view);
        settings.grid_height_chosen = self.panel_sizes.grid;
        settings.grid_height_tracks = self.panel_sizes.grid_tracks;
        settings.mixer_height_chosen = self.panel_sizes.mixer;
        settings.sync_strip_height_chosen = self.panel_sizes.strip;
        settings.track_panel_width = self.panel_sizes.track_panel;
        settings.edit_panel_width = self.panel_sizes.edit_panel;
        settings.window = self.last_window;
        settings.metronome_volume = self.playback.metronome_volume();
        settings.click_sound = self.playback.click_sound().id().to_owned();
        settings.note_tools = self.note_tools.to_settings();
        settings.metronome = self.playback.metronome();
        settings.count_in = self.playback.count_in();
        settings.set_count_in_kind(self.playback.count_in_kind());
        settings.count_in_loops = self.playback.count_in_loops();
        settings.playback_speed = self.playback.speed();
        let trainer = self.playback.trainer();
        settings.speed_trainer_enabled = trainer.enabled;
        settings.speed_trainer_every = trainer.every;
        settings.speed_trainer_step = trainer.step;
        settings.speed_trainer_target = trainer.target;
        settings.soundfont_path = self.playback.soundfont().map(std::path::Path::to_path_buf);
        settings.prefer_synth = matches!(self.playback.output(), Output::Synth(_));
        settings.modelled_guitars = self.playback.modelled_guitars();
        settings.plugins = self.playback.plugins_enabled();
        settings.plugin_folders = self.settings.plugin_folders.clone();
        settings.last_dialog_dir = self.tasks.last_dir();
        settings.sample_rate = self.playback.sample_rate();
        settings.output_device = self.playback.output_device().map(str::to_owned);
        if settings.output_device.is_none() {
            settings.output_device_name = None;
        }
        settings.string_sounds = self.playback.string_sounds();
        settings.string_chains = self.playback.string_chains().clone();
        settings.drum_parts = self.playback.drum_parts().to_vec();
        settings.midi_port = self.playback.port().map(str::to_owned);
        // Remember every tab backed by a real file, and which one was active. Setting the
        // old single-file key too keeps older versions reopening something sensible.
        settings.open_files = self
            .tabs
            .iter()
            .filter_map(|tab| tab.document.reopen_path().map(std::path::Path::to_path_buf))
            .collect();
        settings.active_file = self
            .tabs
            .get(self.active)
            .and_then(|tab| tab.document.reopen_path())
            .map(std::path::Path::to_path_buf);
        settings.last_file = settings
            .active_file
            .clone()
            .or_else(|| settings.open_files.first().cloned());
        // Where each open tab's cursor and selection are, so opening the file again returns
        // there. The active tab goes first (it is the newest), the others keep their order.
        let positions: Vec<FilePosition> = self
            .tabs
            .iter()
            .filter_map(|tab| {
                tab.document
                    .reopen_path()
                    .map(|path| FilePosition::of_tab(path, tab))
            })
            .collect();
        for position in positions {
            settings.remember_position(position);
        }
        if let Some(position) = self.tabs.get(self.active).and_then(|tab| {
            tab.document
                .reopen_path()
                .map(|path| FilePosition::of_tab(path, tab))
        }) {
            settings.remember_position(position);
        }
        settings.store_shortcuts(&self.keymap);
        // A browser cannot reopen a local path: there is nothing to restore at the next
        // start. Recent songs stay where the browser kept a copy (`song_store`); the
        // others could not be opened (the user picks the file again).
        #[cfg(target_arch = "wasm32")]
        {
            settings.open_files.clear();
            settings.active_file = None;
            settings.last_file = None;
            settings.file_positions.clear();
            settings.recent_files.retain(|path| {
                path.file_name()
                    .is_some_and(|name| crate::song_store::is_kept(&name.to_string_lossy()))
            });
            settings.window = None;
            settings.soundfont_path = None;
        }
        settings
    }

    /// Writes the settings where this platform keeps them (a JSON file on the desktop,
    /// `localStorage` in a browser). Errors go to the messages (the bell).
    /// Puts the side panels and the song grid back to their usual sizes (the way out of a
    /// layout a stored size made unusable).
    pub(super) fn reset_panel_sizes(&mut self) {
        self.panel_sizes = PanelSizes::default();
        self.save_settings();
    }

    pub fn save_settings(&mut self) {
        let settings = self.settings();
        self.settings_store.set(settings.clone());
        self.settings = settings;
    }

    /// Writes the settings once a change has settled (half a second), retrying a failed
    /// save; takes in what another running instance saved meanwhile.
    fn tick_settings(&mut self, ctx: &egui::Context) {
        let tick = self.settings_store.tick(web_time::Instant::now());
        if let craft_settings::SaveStatus::Failed(error) = &tick.status {
            self.notice = Some(format!("The settings were not saved: {error}"));
        }
        if let Some(deadline) = tick.next_deadline {
            ctx.request_repaint_after(deadline.saturating_duration_since(web_time::Instant::now()));
        }
        for moved in self.settings_store.take_moved_aside() {
            self.notice = Some(format!(
                "The settings file was damaged; it was kept as {} and saved again.",
                moved.display()
            ));
        }
        if self.settings_store.take_merged_change() {
            self.settings = self.settings_store.get().clone();
        }
    }

    /// Switches the music font: every tab is laid out again with the font's metrics. A
    /// font that cannot be loaded keeps the one shown (with a notice).
    pub(super) fn set_music_font(&mut self, choice: gscore_layout::MusicFontChoice) {
        if self.view.music_font == choice {
            return;
        }
        match Fonts::with_music(choice) {
            Ok(fonts) => {
                self.fonts = Ok(fonts);
                self.view.music_font = choice;
                for tab in &mut self.tabs {
                    tab.document.forget_layouts();
                    if let Some(diff) = tab.diff.as_deref_mut() {
                        diff.clear_preview();
                    }
                }
                self.recent.forget_preview_keeping_selection();
            }
            Err(error) => {
                self.notice = Some(format!("{} cannot be used: {error}", choice.name()));
            }
        }
    }

    /// Shows `notice` to the user (for example a problem with the keymap file).
    pub fn set_notice(&mut self, notice: impl Into<String>) {
        self.notice = Some(notice.into());
    }

    /// Whether a background job (opening, saving, a file dialog) is running.
    pub fn is_busy(&self) -> bool {
        self.tasks.busy()
    }

    /// The active tab's index, if any.
    pub fn active_tab(&self) -> Option<usize> {
        self.tabs.get(self.active).map(|_| self.active)
    }

    /// The number of open tabs.
    pub fn tab_count(&self) -> usize {
        self.tabs.len()
    }

    /// The open document (the active tab's).
    pub fn document(&self) -> Option<&Document> {
        self.tabs.get(self.active).map(|tab| &tab.document)
    }

    /// The document in `index` (for tests and inspection), if it exists.
    pub fn tab_document(&self, index: usize) -> Option<&Document> {
        self.tabs.get(index).map(|tab| &tab.document)
    }

    /// The open document, to change it (its editor and cursor).
    pub fn document_mut(&mut self) -> Option<&mut Document> {
        self.tabs.get_mut(self.active).map(|tab| &mut tab.document)
    }

    /// The shown track of the active tab (0-based).
    pub fn shown_track(&self) -> usize {
        self.tabs.get(self.active).map_or(0, |tab| tab.track)
    }

    /// The tracks the active tab's score shows, top to bottom (the cursor's track among
    /// them); empty without a document.
    pub fn score_tracks(&self) -> Vec<usize> {
        self.tabs
            .get(self.active)
            .map(|tab| tab.shown_tracks())
            .unwrap_or_default()
    }

    /// Sets the active tab's shown track.
    pub fn set_shown_track(&mut self, track: usize) {
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.track = track;
        }
    }

    /// The selected measure range of the active tab, if any.
    pub fn selection(&self) -> Option<crate::state::MeasureSelection> {
        self.tabs.get(self.active).and_then(|tab| tab.selection)
    }

    /// Sets the active tab's measure selection (the grid and the page share it).
    pub fn set_selection(&mut self, selection: Option<crate::state::MeasureSelection>) {
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.selection = selection;
        }
    }

    /// The newest message for the user, if any (one not yet taken into the bell's list
    /// first).
    pub fn notice(&self) -> Option<&str> {
        self.notice
            .as_deref()
            .or_else(|| self.inbox.latest().map(|message| message.text.as_str()))
    }

    /// Whether the tuner is open (its window, or the practice view's drawer page).
    pub fn tuner_open(&self) -> bool {
        self.tuner.is_some()
    }

    /// Whether the list of messages under the bell is open.
    pub fn messages_open(&self) -> bool {
        self.inbox.open
    }

    /// The status bar's last confirmation, if any.
    pub fn status(&self) -> Option<&str> {
        self.status.as_deref()
    }

    /// Whether a question is waiting for the user's answer.
    pub fn has_dialog(&self) -> bool {
        self.dialog.is_some()
    }

    /// Playback (built-in synthesizer or MIDI output).
    pub fn playback(&self) -> &Playback {
        &self.playback
    }

    /// Playback, to change it.
    pub fn playback_mut(&mut self) -> &mut Playback {
        &mut self.playback
    }

    /// Opens the settings window (also used by the snapshot example).
    pub fn open_settings(&mut self) {
        self.open_settings_window();
    }

    /// The view state (theme, zoom, track).
    pub fn view(&self) -> &ViewState {
        &self.view
    }

    /// The view state, to change it.
    pub fn view_mut(&mut self) -> &mut ViewState {
        &mut self.view
    }

    /// The keymap in use.
    pub fn keymap(&self) -> &Keymap {
        &self.keymap
    }

    fn apply_theme(&mut self, ctx: &egui::Context) {
        // The chrome stays dark; the score's theme only changes how the page is drawn,
        // which reads `view.theme` every frame. A change needs one more frame.
        let interface = self.view.interface_zoom();
        if self.applied_interface_zoom != Some(interface) {
            ctx.set_zoom_factor(interface);
            self.applied_interface_zoom = Some(interface);
        }
        // "Like the system" watches the desktop's preference only while chosen; on Windows
        // and macOS winit reports it to egui and the watcher would know no theme.
        #[cfg(all(unix, not(target_os = "macos"), not(target_arch = "wasm32")))]
        if self.view.theme == ThemeChoice::System && self.appearance.0.is_none() {
            let ctx = ctx.clone();
            self.appearance.0 =
                craft_platform::appearance::Watcher::start(move || ctx.request_repaint());
        }
        let applied = (self.view.theme, self.system_dark_from(ctx));
        if self.applied_theme != Some(applied) {
            ctx.request_repaint();
            self.applied_theme = Some(applied);
        }
    }

    /// Whether the desktop asks for a dark appearance (as last seen): the portal's answer
    /// where there is one, else the window system's, else light.
    fn system_dark_from(&self, ctx: &egui::Context) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(theme) = self
            .appearance
            .0
            .as_ref()
            .and_then(|watcher| watcher.current())
        {
            return theme == craft_platform::appearance::Theme::Dark;
        }
        ctx.system_theme() == Some(egui::Theme::Dark)
    }

    /// Whether the desktop asks for a dark appearance, as the last frame saw it.
    pub(super) fn system_dark(&self) -> bool {
        self.applied_theme.is_some_and(|(_, dark)| dark)
    }

    /// Writes the SoundFont's state to the page: its loading screen shows the download
    /// (`web/index.html`), and the smoke test waits for it.
    #[cfg(target_arch = "wasm32")]
    fn mark_browser_sound(&mut self, ctx: &egui::Context) {
        if self.playback.is_loading() {
            // Report the download's progress too, so a stuck one is visible in the page.
            if let Some((done, total)) = self.playback.load_progress()
                && total > 0
                && let Some(window) = web_sys::window()
                && let Some(document) = window.document()
                && let Some(body) = document.body()
            {
                let percent =
                    u16::try_from(done.saturating_mul(100).checked_div(total).unwrap_or(0))
                        .unwrap_or(0)
                        .min(100);
                let _ = body.set_attribute("data-guitarscore-sound-progress", &percent.to_string());
                // Bytes as "done total", for the loading screen's megabytes.
                let _ =
                    body.set_attribute("data-guitarscore-sound-bytes", &format!("{done} {total}"));
            }
            // After the download: how far the worklet is in preparing it, and what it does.
            if let Some((fraction, step)) = self.playback.prepare_progress()
                && let Some(window) = web_sys::window()
                && let Some(document) = window.document()
                && let Some(body) = document.body()
            {
                let _ = body
                    .set_attribute("data-guitarscore-sound-prepared", &format!("{fraction:.2}"));
                let _ = body.set_attribute("data-guitarscore-sound-step", &step);
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            return;
        }
        // A player that never started (the browser refused audio) has loaded nothing.
        let value = match self.playback.browser_error() {
            Some(error) => format!("error: {error}"),
            None if !self.playback.is_connected() => "error: no audio output".to_owned(),
            None => "loaded".to_owned(),
        };
        if self.browser_sound.as_deref() == Some(value.as_str()) {
            return;
        }
        if let Some(window) = web_sys::window()
            && let Some(document) = window.document()
            && let Some(body) = document.body()
        {
            // A failure to set a debug attribute must not affect the editor.
            let _ = body.set_attribute("data-guitarscore-sound", &value);
            // How long the page took from its script starting to the SoundFont being
            // ready: the build's smoke test reports it (download plus worklet parse).
            if value == "loaded"
                && let Some(started) = js_sys::Reflect::get(
                    window.as_ref(),
                    &wasm_bindgen::JsValue::from_str("__guitarscoreStarted"),
                )
                .ok()
                .and_then(|value| value.as_f64())
                && let Some(performance) = window.performance()
            {
                let millis = (performance.now() - started).max(0.0).round();
                let _ = body.set_attribute("data-guitarscore-sound-ms", &format!("{millis:.0}"));
            }
        }
        self.browser_sound = Some(value);
    }

    /// Saves the settings and closes the tabs (on the desktop, their recovery folders).
    /// Once: on macOS it runs before the app terminates, and a later `on_exit` would save
    /// the open files as none. A window backend calls this when its window closes, before
    /// the process-level shutdown ([`crate::startup::shutdown`] on the desktop).
    pub fn shutdown(&mut self) {
        if self.exited {
            return;
        }
        self.exited = true;
        // A start from now on opens its own window.
        #[cfg(not(target_arch = "wasm32"))]
        drop(self.later_starts.take());
        // A download still running must not keep going after the window is gone.
        #[cfg(not(target_arch = "wasm32"))]
        self.stop_install_at_exit();
        // A new build that started and is quit normally is healthy, however soon.
        #[cfg(not(target_arch = "wasm32"))]
        self.confirm_update_at_exit();
        self.save_settings();
        if let Err(error) = self.settings_store.flush() {
            eprintln!("guitarscore: the settings were not saved: {error}");
        }
        // Only a normal exit, where every tab was asked about and the user chose Save or
        // Discard (`close_window` set `may_close`), deletes the recovery folders. An exit
        // that never got that far (the window was destroyed by the system, a signal, a
        // window backend's close was missed) keeps them, so the next start offers the
        // unsaved work instead of silently losing it.
        if !self.save_close.may_close() && self.tabs.iter().any(|tab| tab.document.is_dirty()) {
            log::warn!(
                target: "gscore_app::recovery",
                "exiting without the close questions; keeping {} recovery folder(s)",
                self.tabs.iter().filter(|tab| tab.document.is_dirty()).count()
            );
        }
        for mut tab in self.tabs.drain(..) {
            if self.save_close.may_close() {
                tab.document.close(true);
            } else {
                // Write what the last frame did not record yet, then drop the document,
                // which keeps its journal folder for the next start.
                if tab.document.is_dirty() {
                    tab.document.snapshot();
                }
                drop(tab);
            }
        }
    }

    fn apply_title(&mut self, ctx: &egui::Context) {
        let title = self.tabs.get(self.active).map_or_else(
            || "GuitarScore".to_owned(),
            |tab| {
                let changed = if tab.document.is_dirty() { "• " } else { "" };
                format!("{changed}{} — GuitarScore", tab.display_title())
            },
        );
        if title != self.applied_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.applied_title = title;
        }
    }
}

impl GuitarScoreApp {
    /// The full interface: title bar, toolbar, status bar, the song grid, the side panels,
    /// the tab strip and the page.
    fn full_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let ctx = ctx.clone();
        egui::Panel::top("title_bar")
            .frame(style::chrome_frame(&ctx, 0))
            .exact_size(title_bar::TITLE_BAR_HEIGHT)
            .resizable(false)
            .show(ui, |ui| self.title_bar(ui, true));
        // A diff or merge tab is read-only and has its own header, grid and panels.
        let special_tab = self
            .tabs
            .get(self.active)
            .is_some_and(|tab| tab.is_diff() || tab.is_merge());
        // Editing a bar of a merge: the banner owns Save and Discard, so the tab strip
        // (its Save and tab switching) and the track panel (song title, track sounds) are
        // not offered; the bar edit only touches the bar's music.
        let merge_edit = self.tabs.get(self.active).is_some_and(Tab::is_merge_edit);
        if special_tab {
            if !self.tabs.is_empty() {
                egui::Panel::top("tabs")
                    .frame(style::panel_frame(&ctx))
                    .show(ui, |ui| {
                        egui::Frame::new()
                            .inner_margin(egui::Margin::symmetric(6, 2))
                            .show(ui, |ui| self.tab_bar(ui));
                    });
            }
            if self.tabs.get(self.active).is_some_and(|tab| tab.is_merge()) {
                self.merge_ui(ui, &ctx);
            } else {
                self.diff_ui(ui, &ctx);
            }
            return;
        }
        egui::Panel::top("toolbar")
            .frame(style::chrome_frame(&ctx, 5))
            .show(ui, |ui| self.toolbar(ui));
        // A merge's bar being edited: its banner (Save, Discard, mine and theirs) on top.
        if self.tabs.get(self.active).is_some_and(Tab::is_merge_edit) {
            self.merge_edit_banner(ui, &ctx);
        }
        egui::Panel::bottom("status")
            .frame(style::chrome_frame(&ctx, 3))
            .show(ui, |ui| self.status_bar(ui));
        if self.view.show_track_grid && self.document().is_some() {
            // Until the user drags it, the grid is just tall enough for its tracks (up to
            // eight) and the master row, and follows when tracks come and go: a panel id per
            // fitting height makes egui take the new default. The mixer view has its own,
            // taller default and its own remembered height.
            let tracks = self.document().map_or(1, |d| d.song().track_count());
            let media_rows = self
                .document()
                .and_then(|d| MediaState::of_song(d.song()))
                .as_ref()
                .map_or(0, |media| grid::media_row_count(Some(media)));
            // The open automation lanes are as high as a few rows each.
            let lane_rows = self.tabs.get(self.active).map_or(0, |tab| {
                let lanes = tab
                    .lanes
                    .iter()
                    .filter(|lane| lane.track().is_none_or(|t| t < tracks));
                lanes
                    .map(|lane| lane.rows(tab.unfolded))
                    .fold(0, usize::saturating_add)
            });
            let rows_total = tracks.saturating_add(media_rows).saturating_add(lane_rows);
            let fit_rows = tracks
                .min(grid::OPEN_ROWS)
                .saturating_add(media_rows)
                .saturating_add(lane_rows);
            let mixer = self.view.grid_mixer;
            let (fit, min, max, chosen, id) = if mixer {
                let chosen = self.panel_sizes.mixer;
                let id = match chosen {
                    Some(_) => "mixer_chosen".to_owned(),
                    None => "mixer_fit".to_owned(),
                };
                (
                    grid::MIXER_HEIGHT,
                    grid::MIXER_MIN_HEIGHT,
                    grid::MIXER_MAX_HEIGHT,
                    chosen,
                    id,
                )
            } else {
                let fit = grid::opening_height(tracks, media_rows.saturating_add(lane_rows));
                let chosen =
                    chosen_grid_height(self.panel_sizes.grid, self.panel_sizes.grid_tracks, tracks);
                let id = match chosen {
                    Some(_) => "track_grid_chosen".to_owned(),
                    None => format!("track_grid_fit_{fit_rows}"),
                };
                (
                    fit,
                    grid::height_for(0),
                    grid::height_for(rows_total),
                    chosen,
                    id,
                )
            };
            // Never taller than the window leaves room for: in a short window (a phone, a
            // browser coming back from the practice view) the grid and the sync strip above
            // it took all of it, the score was gone and the panels' borders out of reach.
            // The strip (drawn next, above the grid) and some of the score keep theirs.
            let strip = if self.shows_media_strip() {
                self.panel_sizes.strip.unwrap_or(media_strip::STRIP_HEIGHT)
            } else {
                0.0
            };
            let room = (ui.available_height() - strip - SCORE_MIN_HEIGHT)
                .floor()
                .max(min);
            // Only a window too short for the panel changes it (egui lets a default above
            // the maximum raise it: the fitting height may be a little over).
            let screen_bound = room < max.max(chosen.unwrap_or(fit));
            let (max, fit, chosen) = if screen_bound {
                (
                    max.min(room),
                    fit.min(room),
                    chosen.map(|height| height.min(room)),
                )
            } else {
                (max, fit, chosen)
            };
            // A double-click on the border puts the grid back to its first height.
            let fit_id = if mixer {
                "mixer_fit".to_owned()
            } else {
                format!("track_grid_fit_{fit_rows}")
            };
            let reset = panel_border_double_clicked(ui, &id);
            if reset {
                forget_panel(ui, &id);
                forget_panel(ui, &fit_id);
                if mixer {
                    self.panel_sizes.mixer = None;
                } else {
                    self.panel_sizes.grid = None;
                    self.panel_sizes.grid_tracks = None;
                }
                self.save_settings();
                ui.ctx().request_repaint();
            }
            let panel = egui::Panel::bottom(id)
                .resizable(true)
                .min_size(min)
                .max_size(max)
                .default_size(chosen.unwrap_or(fit))
                .frame(style::panel_frame(&ctx))
                .show(ui, |ui| {
                    // The video docks at the right of the grid (M27), beside the bars and
                    // the waveform, instead of floating over the score.
                    let full = ui.available_rect_before_wrap();
                    let docks = self.docks_video();
                    let default_width = (full.width() * 0.32).clamp(280.0, 480.0);
                    let width = if docks {
                        self.video
                            .dock_width
                            .unwrap_or(default_width)
                            .clamp(280.0, full.width() * 0.7)
                    } else {
                        0.0
                    };
                    let grid_rect = egui::Rect::from_min_max(
                        full.min,
                        egui::pos2(full.max.x - width, full.max.y),
                    );
                    ui.scope_builder(egui::UiBuilder::new().max_rect(grid_rect), |ui| {
                        egui::Frame::new()
                            .inner_margin(egui::Margin::symmetric(8, 4))
                            .show(ui, |ui| self.track_grid(ui));
                    });
                    if docks {
                        let pane = egui::Rect::from_min_max(
                            egui::pos2(full.max.x - width + 6.0, full.min.y),
                            full.max,
                        );
                        ui.scope_builder(egui::UiBuilder::new().max_rect(pane), |ui| {
                            self.video_dock(ui);
                        });
                        // The split's vertical handle: drag it to make the video pane
                        // wider or narrower; the width is kept for the session.
                        let x = full.max.x - width;
                        let handle = egui::Rect::from_min_max(
                            egui::pos2(x - 3.0, full.min.y),
                            egui::pos2(x + 3.0, full.max.y),
                        );
                        let response = ui.interact(
                            handle,
                            ui.scope_id().with("video_dock_split"),
                            egui::Sense::click_and_drag(),
                        );
                        // A double-click puts the pane back to its first width.
                        if response.double_clicked() {
                            self.video.dock_width = None;
                        }
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::Splitter,
                                true,
                                "Video pane width",
                            )
                        });
                        let active = response.hovered() || response.dragged();
                        if active {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                        }
                        // Always a border, so the split can be found; brighter while it
                        // is hovered or dragged.
                        // The same lines as the panels' own borders.
                        let stroke = if response.dragged() {
                            ui.style().visuals.widgets.active.fg_stroke
                        } else if active {
                            ui.style().visuals.widgets.hovered.fg_stroke
                        } else {
                            ui.style().visuals.widgets.noninteractive.bg_stroke
                        };
                        ui.painter().vline(x, full.y_range(), stroke);
                        if response.dragged() {
                            let width =
                                (width - response.drag_delta().x).clamp(200.0, full.width() * 0.7);
                            self.video.dock_width = Some(width);
                            ui.ctx().request_repaint();
                        }
                    }
                });
            let height = panel.response.rect.height();
            // A height other than the fitting one means the user dragged the edge (not on
            // the frame a double-click reset it: the panel still had its old height). One
            // held at the window's limit is not a choice: the chosen height stays for a
            // larger window.
            let held = screen_bound && (height - max).abs() <= 1.0;
            if !reset && !held && (chosen.is_some() || (height - fit).abs() > 1.0) {
                if mixer {
                    self.panel_sizes.mixer = Some(height);
                } else {
                    self.panel_sizes.grid = Some(height);
                    self.panel_sizes.grid_tracks = Some(tracks);
                }
            }
        }
        // The sync strip, above the grid (M27). Its top edge is the drag border (with the
        // grid's separator line and resize cursor); the panel keeps the exact height set
        // there, and the border's drag is not overwritten by the clamped height meanwhile.
        if self.shows_media_strip() {
            let default = media_strip::STRIP_HEIGHT;
            let mut resizing = false;
            // The score keeps some room under a strip in a short window too.
            let fits = (ui.available_height() - SCORE_MIN_HEIGHT).max(STRIP_MIN_HEIGHT);
            let panel = egui::Panel::bottom("media_strip")
                .exact_size(self.panel_sizes.strip.unwrap_or(default).min(fits))
                .frame(style::panel_frame(&ctx))
                .show(ui, |ui| {
                    resizing = self.sync_strip_border(ui);
                    egui::Frame::new()
                        .inner_margin(egui::Margin {
                            left: 4,
                            right: 4,
                            top: 0,
                            bottom: 4,
                        })
                        .show(ui, |ui| self.media_strip(ui));
                });
            // A height the border's drag set is kept, never the one it is on its way to,
            // nor one the window's room held (it comes back in a larger window).
            if !resizing && panel.response.rect.height() < fits - 1.0 {
                let height = panel.response.rect.height();
                let stored = self.panel_sizes.strip.unwrap_or(default);
                if (height - stored).abs() > 1.0 {
                    self.panel_sizes.strip = Some(height);
                }
            }
        }
        // A narrow window (a phone) has room for the score and one side panel only.
        let (edit, track) = one_side_panel(
            ui.available_width() < ONE_SIDE_PANEL_BELOW,
            (self.view.show_edit_panel, self.view.show_track_panel),
            self.seen_panels,
        );
        self.view.show_edit_panel = edit;
        self.view.show_track_panel = track;
        self.seen_panels = (edit, track);
        if !merge_edit && self.view.show_track_panel && self.document().is_some() {
            // Never wider than leaves the edit palette and the score their room: a stored
            // width (or a broken one) must not cover the window and put the edge out of
            // reach. The remembered width is where the panel starts; the room left is how
            // far it may be dragged, so shrinking it does not narrow what it can grow to.
            if panel_border_double_clicked(ui, "track_panel") {
                forget_panel(ui, "track_panel");
                self.panel_sizes.track_panel = None;
                self.save_settings();
            }
            let room = (ui.available_width() - 500.0).max(200.0);
            let width = panel_width(self.panel_sizes.track_panel, 280.0, room);
            let panel = egui::Panel::right("track_panel")
                .resizable(true)
                .min_size(200.0)
                .max_size(room)
                .default_size(width)
                .frame(style::panel_frame(&ctx))
                .show(ui, |ui| {
                    self.track_panel(ui);
                });
            self.panel_sizes.track_panel = Some(panel.response.rect.width());
        }
        if self.view.show_edit_panel && self.document().is_some() {
            if panel_border_double_clicked(ui, "edit_palette") {
                forget_panel(ui, "edit_palette");
                self.panel_sizes.edit_panel = None;
                self.save_settings();
            }
            let room = (ui.available_width() - 300.0).max(200.0);
            let width = panel_width(self.panel_sizes.edit_panel, 250.0, room);
            let panel = egui::Panel::left("edit_palette")
                .resizable(true)
                .min_size(200.0)
                .max_size(room)
                .default_size(width)
                .frame(style::panel_frame(&ctx))
                .show(ui, |ui| {
                    self.edit_palette(ui);
                });
            self.panel_sizes.edit_panel = Some(panel.response.rect.width());
        }
        // The tab strip sits below the toolbar, between the side panels: because it is
        // created after them, it spans only the central column.
        if !self.tabs.is_empty() && !merge_edit {
            egui::Panel::top("tabs")
                .frame(style::panel_frame(&ctx))
                .show(ui, |ui| {
                    egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(6, 2))
                        .show(ui, |ui| self.tab_bar(ui));
                });
        }
        egui::CentralPanel::default()
            .frame(style::canvas_frame(&ctx))
            .show(ui, |ui| {
                // A bug in drawing must not take the app down: contain it and tell the user.
                let drawn = catch_unwind(AssertUnwindSafe(|| self.page_view(ui)));
                if drawn.is_err() {
                    self.notice = Some(
                        "Drawing the page failed unexpectedly; a crash report was written"
                            .to_owned(),
                    );
                }
            });
    }
}

/// The desktop appearance watcher, once "Like the system" was chosen (Linux and the BSDs).
#[cfg(not(target_arch = "wasm32"))]
struct SystemAppearance(Option<craft_platform::appearance::Watcher>);

#[cfg(not(target_arch = "wasm32"))]
impl std::fmt::Debug for SystemAppearance {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("SystemAppearance")
            .field(
                &self
                    .0
                    .as_ref()
                    .map(craft_platform::appearance::Watcher::current),
            )
            .finish()
    }
}

impl GuitarScoreApp {
    /// Runs before every [`Self::frame`], and also while the window is minimized or hidden,
    /// where no frame runs: a close then (logging out, the taskbar's Close) must still be
    /// held for unsaved changes (`craft-quit`'s rule). A window backend calls this once per
    /// iteration, before the frame.
    pub fn logic(&mut self, ctx: &egui::Context) {
        self.handle_close_request(ctx);
    }

    /// A `ui.click`/`ui.key`/`ui.drag` from the automation channel becomes this frame's
    /// input, as if a person had made it (M26). A window backend calls this with the input
    /// it is about to hand egui, before [`Self::frame`].
    pub fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if self.key_order.split(&mut raw_input.events) {
            ctx.request_repaint();
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.inject_control_input(ctx, raw_input);
        // egui-winit's clipboard shortcuts are off on Windows: the clipboard events are
        // made here, leaving Ctrl+Insert and Shift+Insert to the keymap outside text fields.
        #[cfg(target_os = "windows")]
        crate::clipboard_keys::translate(
            &mut raw_input.events,
            ctx.egui_wants_keyboard_input(),
            crate::clipboard_keys::read_text,
        );
    }

    /// The app's frame: input handling, playback, the interface and its windows. A window
    /// backend calls this after [`Self::raw_input_hook`] and [`Self::logic`] with the root
    /// `ui` egui built, and `host` for the services of its window.
    pub fn frame(&mut self, ui: &mut egui::Ui, host: &mut dyn DesktopHost) {
        let ctx = ui.ctx().clone();
        // The app's window, for file dialogs and plugin editors to stay in front of.
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.native_window = host.native_window_id();
        }
        #[cfg(target_arch = "wasm32")]
        let _ = host;
        self.tick_settings(&ctx);
        self.begin_messages();
        // Wayland never tells the position; the size and the mode are kept regardless.
        if let Some(window) =
            ctx.input(|input| WindowState::of_viewport(input.viewport(), self.last_window))
        {
            self.last_window = Some(window);
        }
        self.handle_events(&ctx);
        #[cfg(not(target_arch = "wasm32"))]
        self.auto_save(ctx.input(|input| input.time), &ctx);
        self.track_pointer(&ctx);
        // Requests from the automation channel (M26): drained before anything is drawn,
        // so what they change shows in this frame.
        #[cfg(not(target_arch = "wasm32"))]
        self.poll_control(&ctx);
        #[cfg(not(target_arch = "wasm32"))]
        self.open_from_later_starts(&ctx);
        #[cfg(target_arch = "wasm32")]
        self.mark_browser_sound(&ctx);
        #[cfg(target_arch = "wasm32")]
        self.take_share_link(&ctx);
        // The page asks before it is left while a song has unsaved edits: its stored
        // copies are as of the last pause in editing, not the last keystroke.
        #[cfg(target_arch = "wasm32")]
        {
            crate::web::set_unsaved(self.tabs.iter().any(|tab| tab.document.is_dirty()));
            // A panic ends the page and a closed tab ends it too: the crash screen and
            // the next visit offer these copies instead.
            self.keep_rescue_copies(&ctx);
            self.ask_about_rescued_copies(&ctx);
            // The screen stays on while a song plays (or counts in), if asked for.
            let sounding = self.playback.state() == gscore_play::PlayState::Playing
                || self.playback.count_in_pending();
            let now = ctx.input(|input| input.time);
            wake_lock::keep_screen_on(self.settings.keep_screen_on && sounding, now);
        }
        // A file dropped on the window opens like File > Open (asking about unsaved work).
        // A browser drop is read asynchronously; a native one is a path to read.
        #[cfg(target_arch = "wasm32")]
        if let Some(file) = ctx.input(|input| input.raw.dropped_files.first().cloned())
            && let Err(error) = self.tasks.open_dropped(file, &ctx)
        {
            self.notice = Some(error);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = ctx.input(|input| {
            input
                .raw
                .dropped_files
                .first()
                .map(|file| file.path().to_path_buf())
        }) {
            self.open(path, &ctx);
        }
        self.search_recoverable(&ctx);
        self.apply_theme(&ctx);
        // Keys first, before any widget sees them (a focused button would take Space).
        // While a file dialog is open the app takes none: the dialog has the user's
        // attention, and a click or a key behind it must not change the song.
        if !self.tasks.dialog_open() && self.command_palette.is_none() {
            self.interface_zoom_keys(&ctx);
            // The Sound chain board's keys first, while it has the keyboard.
            self.take_sound_chain_keys(&ctx);
            // The Video window's YouTube shortcuts, while it is the top layer.
            self.take_video_keys(&ctx);
            // The sync strip's marker keys, while it has the keyboard (M27).
            self.take_media_strip_keys(&ctx);
            // The arrow keys, while something is selected in the design mode.
            self.take_design_keys(&ctx);
            self.share_clipboard();
            self.handle_keys(&ctx);
            self.step_entry_tick(&ctx);
            self.deferred_audition_tick(&ctx);
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.poll_midi_input(&ctx);
        self.poll_live_input(&ctx);
        // A count-in that has finished starts the song it was counting in.
        self.poll_count_in();
        // Another tab may hold other choices of what plays its tracks, their MIDI-out
        // ports and channels, other tones and other sends into the compressor bus, and
        // other mixer buses: hand them over when the open song is another or changed.
        self.sync_song_sound_if_changed();
        // The open song's recording, decoded in the background, plays along.
        self.sync_recording(&ctx);
        self.tell_media_problem();
        // Every song about as loud: measured in the background, the gain to playback.
        #[cfg(not(target_arch = "wasm32"))]
        self.update_song_loudness(&ctx);
        // Settings changed in a plugin's own editor go into its track's tone.
        self.ask_plugin_states_for_autosave(&ctx);
        self.take_plugin_states();
        // An editor asked for before its plugin ran opens once it runs.
        self.open_pending_editor(&ctx);
        // A library that crashed while scanning is not opened again.
        self.collect_blocked_plugins();
        // Keep a loop of the selected measures going; a new selection turns it on.
        self.auto_loop();
        self.poll_loop();
        // The song played to its end: back to where it started, if asked for.
        self.poll_song_end();
        // A beat chosen while the SoundFont loaded plays once it is ready.
        match self.playback.poll_preview() {
            Ok(true) => ctx.request_repaint_after(std::time::Duration::from_millis(50)),
            Ok(false) => {}
            Err(error) => self.notice = Some(error),
        }
        // A Play pressed while the SoundFont loaded starts once it is ready.
        if let Some(tab) = self.tabs.get(self.active) {
            match self.playback.poll_pending_play(tab.document.song()) {
                Ok(true) => ctx.request_repaint_after(std::time::Duration::from_millis(50)),
                Ok(false) => {}
                Err(error) => self.notice = Some(error),
            }
        }
        // An entered note stops after a moment.
        if let Some(left) = self.playback.poll_audition() {
            ctx.request_repaint_after(left);
        }
        // The cursor follows the beat being played; the page scrolls with it.
        self.follow_playback();
        if self.playback.state() == gscore_play::PlayState::Playing {
            // A loop checks its end more often; the position moves every beat otherwise.
            // A gliding cursor moves every frame. The browser redraws with the display
            // (one frame per vsync): a fixed 16 ms timer beats against a 60 Hz refresh and
            // drops the odd frame, so film-smooth motion there asks for the next frame.
            let millis = if self.playback.loop_selection() || self.settings.flowing_cursor {
                16
            } else {
                50
            };
            if cfg!(target_arch = "wasm32") {
                ctx.request_repaint();
            } else {
                let frame = std::time::Duration::from_millis(millis);
                // The beat's light goes on and off in time.
                let blink = self.playback.beat_blink(self.settings.blink_on_beat);
                let light = blink.filter(|_| !self.practice.shown);
                ctx.request_repaint_after(light.map_or(frame, |light| light.left.min(frame)));
            }
        }
        self.apply_title(&ctx);

        self.practice.shown = self.practice_view_shown(&ctx);
        // The practice view has no notifications: a phone has no room for the list, so a
        // message waits (unread, on the bell) for the full interface.
        if self.practice.shown {
            self.inbox.open = false;
        }
        // The grid's video pane sets this again in `full_ui`; the practice view has none.
        self.video.dock_picture = None;
        self.video.dock_clip = None;
        self.practice.video_room = None;
        if self.practice.shown {
            self.practice_ui(ui);
        } else {
            self.full_ui(ui, &ctx);
        }
        self.keep_chosen_voice();
        self.sync_one_voice();
        self.sync_fixed_tempo();
        title_bar::resize_edges(&ctx);
        self.show_dialog(&ctx);
        self.show_new_song_dialog(&ctx);
        self.show_save_template(&ctx);
        self.show_midi_import(&ctx);
        self.show_lane_point_window(&ctx);
        self.show_point_table(&ctx);
        self.show_paste_around(&ctx);
        self.show_tuning_dialog(&ctx);
        self.show_sound_chain(&ctx);
        self.show_sound_automation(&ctx);
        self.show_plugin_list(&ctx);
        self.show_reverb_bus_window(&ctx);
        self.show_compressor_bus_window(&ctx);
        self.show_chorus_bus_window(&ctx);
        self.show_mix_chain_windows(&ctx);
        self.show_settings_window(&ctx);
        self.show_shortcuts(&ctx);
        self.show_command_palette(&ctx);
        self.show_history(&ctx);
        self.tell_file_lines();
        self.show_score_views(&ctx);
        self.show_track_window(&ctx);
        self.show_about(&ctx);
        self.show_batch_convert(&ctx);
        self.show_logs(&ctx);
        self.show_tuner(&ctx);
        #[cfg(not(target_arch = "wasm32"))]
        self.show_monitor_confirmation(&ctx);
        self.show_note_tools(&ctx);
        self.show_transpose(&ctx);
        self.show_print_dialog(&ctx);
        self.show_palm_mutes(&ctx);
        self.show_bar_lengths(&ctx);
        self.show_stems_window(&ctx);
        self.show_track_colors(&ctx);
        self.show_fingering(&ctx);
        self.show_shape_editors(&ctx);
        self.show_staff_dialogs(&ctx);
        self.show_tuplet_dialog(&ctx);
        self.show_updates(&ctx);
        #[cfg(not(target_arch = "wasm32"))]
        self.update_health_tick(&ctx);
        self.show_video_link_dialog(&ctx);
        self.show_share_dialog(&ctx);
        self.show_sync_marker_dialog(&ctx);
        self.show_video(&ctx);
        self.step_tone_hover(&ctx);
        // What was said this frame shows now, over the windows.
        self.collect_notice();
        self.message_list(&ctx);
        #[cfg(not(target_arch = "wasm32"))]
        self.show_desktop_menu_question(&ctx);
        #[cfg(not(target_arch = "wasm32"))]
        if self.tasks.dialog_open() {
            dialog_lock_sheet(&ctx);
        }
        // Every edit of this frame goes to the recovery journal (one per open document),
        // and so does where the user is, so a recovered document opens there.
        let mut journal_error = None;
        for tab in &mut self.tabs {
            if let Some(error) = tab.document.record_changes() {
                journal_error.get_or_insert(error);
            }
            #[cfg(not(target_arch = "wasm32"))]
            if tab.document.journal_needs_flush() {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
            tab.record_place();
        }
        if let Some(error) = journal_error {
            self.notice = Some(error);
        }
        // A file dialog asked for this frame shows now, on the main thread, with the window
        // as its parent (none in tests, which have no window).
        #[cfg(not(target_arch = "wasm32"))]
        host.show_file_dialogs(&mut self.tasks);
        // A `ui.click`/`ui.key`/`ui.drag` from the automation channel is answered now that
        // this frame has drawn, with the state it produced (M26).
        #[cfg(not(target_arch = "wasm32"))]
        self.answer_control_input(&ctx);
    }
}

/// The eframe adapter: the app in eframe's window, which is the desktop host today.
impl eframe::App for GuitarScoreApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        GuitarScoreApp::logic(self, ctx);
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        GuitarScoreApp::raw_input_hook(self, ctx, raw_input);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let mut host = host::EframeHost::new(frame);
        GuitarScoreApp::frame(self, ui, &mut host);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn on_exit(&mut self) {
        self.shutdown();
    }

    // The browser renderer hands the glow context to `on_exit`; it is not needed.
    #[cfg(target_arch = "wasm32")]
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.shutdown();
    }
}

/// What the sheet over a locked app says.
#[cfg(not(target_arch = "wasm32"))]
const DIALOG_LOCK_NOTE: &str =
    "A file dialog is open: choose a file there or cancel it to go on working here.";

/// A native file dialog is a window of its own: while it is open, a sheet over the
/// app takes clicks (its keys are skipped in `ui`) so nothing behind it changes, and a note
/// near the bottom (where the dialog, centered on the app, does not cover it) says why.
/// The dialog is the app window's child (`Tasks::show_dialogs`), so the desktop keeps it in
/// front and hands it the keyboard when the app is clicked.
#[cfg(not(target_arch = "wasm32"))]
fn dialog_lock_sheet(ctx: &egui::Context) {
    let screen = ctx.content_rect();
    egui::Area::new(egui::Id::unique("gscore-dialog-lock"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let response = ui.allocate_rect(screen, egui::Sense::click_and_drag());
            ui.ctx().set_cursor_icon(egui::CursorIcon::NotAllowed);
            response.on_hover_text(DIALOG_LOCK_NOTE);
        });
    egui::Area::new(egui::Id::unique("gscore-dialog-lock-note"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -48.0))
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.label(DIALOG_LOCK_NOTE);
            });
        });
}

/// The id egui gives the panel `salt` shown in `ui`.
fn panel_id(ui: &egui::Ui, salt: &str) -> egui::Id {
    ui.scope_id().with_salt(egui::IdSalt::new(salt))
}

/// Whether the resize border of the panel `salt` (shown in `ui`) was double-clicked in the
/// last frame: the panel goes back to its first size.
fn panel_border_double_clicked(ui: &egui::Ui, salt: &str) -> bool {
    ui.ctx()
        .read_response(panel_id(ui, salt).with("__resize"))
        .is_some_and(|response| response.double_clicked())
}

/// Forgets the size egui keeps for the panel `salt`, so its default size counts again.
fn forget_panel(ui: &egui::Ui, salt: &str) {
    let id = panel_id(ui, salt);
    ui.ctx()
        .data_mut(|data| data.remove::<egui::containers::panel::PanelState>(id));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn the_locked_app_says_a_file_dialog_is_open() {
        use egui_kittest::kittest::Queryable as _;
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(1000.0, 700.0))
            .build_eframe(|cc| {
                GuitarScoreApp::with_settings(
                    &cc.egui_ctx,
                    None,
                    Keymap::default(),
                    None,
                    Settings::default(),
                    None,
                )
            });
        harness.run();
        assert!(
            harness
                .query_all_by_label_contains("A file dialog is open")
                .next()
                .is_none()
        );
        harness.state_mut().tasks.pretend_dialog_open(true);
        harness.run();
        // The note (and the sheet's tooltip, when the pointer rests on it).
        assert!(
            harness
                .query_all_by_label_contains("A file dialog is open")
                .next()
                .is_some()
        );
        harness.state_mut().tasks.pretend_dialog_open(false);
        harness.run();
        assert!(
            harness
                .query_all_by_label_contains("A file dialog is open")
                .next()
                .is_none()
        );
    }

    #[test]
    fn a_narrow_window_shows_one_side_panel_the_one_just_opened() {
        let both = (true, true);
        assert_eq!(one_side_panel(false, both, (true, false)), both);
        // The track panel was just opened beside the palette: it wins.
        assert_eq!(one_side_panel(true, both, (true, false)), (false, true));
        // The palette was just opened beside the track panel: it wins.
        assert_eq!(one_side_panel(true, both, (false, true)), (true, false));
        // Both at the start: the palette.
        assert_eq!(one_side_panel(true, both, (false, false)), (true, false));
        assert_eq!(one_side_panel(true, (false, true), both), (false, true));
    }

    #[test]
    fn loaded_settings_restore_the_view() {
        let ctx = egui::Context::default();
        let settings = Settings {
            theme: ThemeChoice::Dark,
            zoom: 1.5,
            show_track_panel: false,
            ..Settings::default()
        };
        let app =
            GuitarScoreApp::with_settings(&ctx, None, Keymap::default(), None, settings, None);
        assert_eq!(app.view().theme, ThemeChoice::Dark);
        assert!((app.view().zoom() - 1.5).abs() < 1e-4);
        assert!(!app.view().show_track_panel);
        assert!(app.document().is_none());
    }

    #[test]
    fn the_window_state_is_only_saved_when_it_makes_sense() {
        let ctx = egui::Context::default();
        let settings = Settings {
            window: Some(WindowState {
                x: Some(f32::NAN),
                y: Some(0.0),
                width: -10.0,
                height: 0.0,
                maximized: false,
                fullscreen: false,
            }),
            ..Settings::default()
        };
        let app =
            GuitarScoreApp::with_settings(&ctx, None, Keymap::default(), None, settings, None);
        assert!(app.last_window.is_none());
    }

    /// A tab with one guitar track, played by a hardware synthesizer when `midi_out`.
    fn guitar_tab(app: &mut GuitarScoreApp, name: &str, midi_out: bool) {
        let mut song =
            gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 1).expect("a song");
        if midi_out {
            let sound = song_state::TrackSound {
                engine: Some(song_state::SoundEngine::MidiOut),
                ..song_state::TrackSound::default()
            };
            let _ = song
                .set_track_sound_state(gscore_model::TrackIndex::new(0), sound.json())
                .expect("the state is set");
        }
        app.push_tab(Document::new(
            PathBuf::from(format!("{name}.gp")),
            song,
            gscore_session::FileFormat::Gp,
        ));
    }

    #[test]
    fn a_copy_during_synthetic_input_stays_off_the_system_clipboard() {
        let ctx = egui::Context::default();
        let copies = |synthetic: bool| {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                set_synthetic_input(ui.ctx(), synthetic);
                copy_text(ui.ctx(), "copied".to_owned());
                set_synthetic_input(ui.ctx(), false);
            });
            output.textures_delta.clear();
            output
                .platform_output
                .commands
                .iter()
                .filter(|command| matches!(command, egui::OutputCommand::CopyText(_)))
                .count()
        };
        assert_eq!(copies(false), 1, "a person's copy reaches the system");
        assert_eq!(copies(true), 0, "an agent's copy does not");
    }

    #[test]
    fn a_looped_beat_selection_loops_just_those_beats() {
        let ctx = egui::Context::default();
        let mut app = GuitarScoreApp::with_settings(
            &ctx,
            None,
            Keymap::default(),
            None,
            Settings::default(),
            None,
        );
        guitar_tab(&mut app, "loop", false);
        let active = app.active;
        let tab = app.tabs.get_mut(active).expect("the tab");
        let spot = |beat: usize| gscore_edit::BeatSpot {
            measure: gscore_model::MeasureIndex::new(0),
            beat: gscore_model::BeatIndex::new(beat),
        };
        let select = |tab: &mut Tab, anchor: usize, focus: usize| {
            tab.document
                .editor_mut()
                .set_selection(Some(gscore_edit::Selection::Beats {
                    staff: gscore_model::StaffIndex::new(0),
                    track: gscore_model::TrackIndex::new(0),
                    voice: gscore_model::VoiceIndex::new(0),
                    anchor: spot(anchor),
                    focus: spot(focus),
                }));
        };
        let quarter = u64::from(gscore_play::PPQ);
        // Beats 1 and 2 of a 4/4 bar: the loop is those beats, not their whole bar.
        select(tab, 1, 2);
        let timeline = tab.document.timeline().expect("a timeline");
        assert_eq!(
            tab.loop_range(tab.document.song(), &timeline),
            Some((quarter, quarter.saturating_mul(3)))
        );
        assert_eq!(
            tab.loop_first().map(|at| at.beat.get()),
            Some(1),
            "a loop starts on its first selected beat"
        );
        // The whole bar keeps its measure range.
        select(tab, 0, 3);
        let timeline = tab.document.timeline().expect("a timeline");
        assert_eq!(
            tab.loop_range(tab.document.song(), &timeline),
            Some((0, quarter.saturating_mul(4)))
        );
        assert_eq!(tab.loop_first().map(|at| at.beat.get()), Some(0));
    }

    #[test]
    fn a_tab_saved_while_another_is_open_keeps_its_own_sound() {
        let ctx = egui::Context::default();
        let mut app = GuitarScoreApp::with_settings(
            &ctx,
            None,
            Keymap::default(),
            None,
            Settings::default(),
            None,
        );
        guitar_tab(&mut app, "hardware", true);
        guitar_tab(&mut app, "plain", false);
        let state = |app: &GuitarScoreApp, index: usize| {
            app.tabs.get(index).and_then(|tab| app.song_state(tab))
        };
        for active in [0, 1] {
            app.active = active;
            // The hardware synthesizer's track saves its engine and its route, whichever
            // tab is open: the route comes from what plays that tab's track.
            let hardware = state(&app, 0).expect("the hardware tab has a state");
            let track = hardware.tracks.first().expect("its track");
            assert_eq!(track.sound.engine, Some(song_state::SoundEngine::MidiOut));
            assert!(track.sound.midi_out.is_some(), "active tab {active}");
            // The plain song never takes the other tab's sound.
            assert_eq!(state(&app, 1), None, "active tab {active}");
        }
    }

    #[test]
    fn the_read_sound_state_follows_every_edit_and_undo() {
        let ctx = egui::Context::default();
        let mut app = GuitarScoreApp::with_settings(
            &ctx,
            None,
            Keymap::default(),
            None,
            Settings::default(),
            None,
        );
        guitar_tab(&mut app, "song", false);
        let send = |app: &GuitarScoreApp| app.tabs.first().map(|tab| tab.track_sound(0).comp_send);
        assert_eq!(send(&app), Some(0));
        app.set_comp_send(0, 80);
        assert_eq!(send(&app), Some(80));
        assert_eq!(app.playback.comp_sends(), [(0, 80)]);
        app.apply_command(gscore_edit::Command::Undo, false);
        assert_eq!(send(&app), Some(0));
        assert!(app.playback.comp_sends().is_empty());
        app.apply_command(gscore_edit::Command::Redo, false);
        assert_eq!(send(&app), Some(80));
        assert_eq!(app.playback.comp_sends(), [(0, 80)]);
    }

    #[test]
    fn a_grid_height_dragged_for_another_track_count_is_not_reused() {
        // Six tracks dragged tall: a one-track song opens at its own fitting height, and
        // switching back to six tracks uses the dragged height again.
        assert_eq!(chosen_grid_height(Some(420.0), Some(6), 1), None);
        assert_eq!(chosen_grid_height(Some(420.0), Some(6), 6), Some(420.0));
        // A height without a count is an old setting: do not trust it.
        assert_eq!(chosen_grid_height(Some(420.0), None, 1), None);
        assert_eq!(chosen_grid_height(None, Some(6), 6), None);
        // The Audio and Video rows add to the fitting height (and the draggable maximum)
        // but do not change which track count a dragged height belongs to.
        assert_eq!(grid::opening_height(1, 2), grid::height_for(3));
        assert_eq!(grid::opening_height(8, 2), grid::height_for(10));
        assert_eq!(chosen_grid_height(Some(420.0), Some(1), 1), Some(420.0));
    }
}
