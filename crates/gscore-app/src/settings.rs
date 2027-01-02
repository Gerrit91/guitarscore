//! The app's settings: view state, panel sizes, window, recent files, keymap and autosave.
//! Plain serializable data, stored as JSON in the user's config directory (`gscore-session`),
//! so it can be inspected and restored without a running app.

use gscore_sound_state::drum_preset::DrumPreset;
use std::path::{Path, PathBuf};
use std::time::Duration;

use gscore_edit::{Keymap, Overrides};
use gscore_session::{RecoveryOptions, SNAPSHOT_EVERY};
use serde::{Deserialize, Serialize};

use crate::state::{ViewState, ZOOM_RANGE};
pub use gscore_sound_state::settings::{
    ChainPreset, ChorusBus, CompressorBus, DrumPartTone, PickupSetting, PluckSetting, PresetTone,
    ReverbBus, StringSound,
};
pub(crate) use gscore_sound_state::settings::{engine_from_id, engine_id, kind_from_id, kind_id};

/// How many recent files the app remembers (the empty workspace and the command palette
/// search them all; File › Open Recent shows the newest [`MENU_RECENT_FILES`]).
pub const MAX_RECENT_FILES: usize = 200;
/// How many recent files the File menu lists, besides the pinned ones.
pub(crate) const MENU_RECENT_FILES: usize = 20;
/// How many recent files can be pinned at the top of the list.
pub const MAX_PINNED_RECENT_FILES: usize = 20;
/// How many commands the command palette offers again.
pub(crate) const MAX_RECENT_COMMANDS: usize = 6;
/// Most tabs remembered to reopen at the next start.
pub const MAX_OPEN_FILES: usize = 64;
/// How many files' cursor and selection positions are remembered.
pub const MAX_FILE_POSITIONS: usize = 64;
/// Most plugin folders the settings keep (a hostile list must not slow every scan).
pub(crate) const MAX_PLUGIN_FOLDERS: usize = 64;
/// Most hidden plugins the settings keep.
pub(crate) const MAX_HIDDEN_PLUGINS: usize = 4096;
/// Most plugin libraries the settings keep blocklisted after a crash while scanning.
pub(crate) const MAX_BLOCKED_PLUGINS: usize = 512;
/// Default interval between recovery snapshots, in seconds.
pub const DEFAULT_AUTOSAVE_SECONDS: u64 = 60;

/// A note tool's window as it was left: open or not, and where it sat.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NoteToolState {
    /// Which tool: `fretboard`, `keyboard` or `drums` (anything else is ignored).
    pub tool: String,
    /// Whether its window was open.
    pub open: bool,
    /// Its window's top-left corner in the app's window (points); `None`: the default place.
    #[serde(default)]
    pub x: Option<f32>,
    /// See `x`.
    #[serde(default)]
    pub y: Option<f32>,
}

/// Which notes the fretboard shows besides the cursor's beat (fainter).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FretboardNotes {
    /// None.
    #[default]
    Beat,
    /// The next beat with notes.
    Next,
    /// The rest of the bar.
    Bar,
}

/// The window's size, position and mode, so it opens the way it was closed.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WindowState {
    /// Left edge in screen points; `None` where the system does not tell (Wayland).
    #[serde(default)]
    pub x: Option<f32>,
    /// Top edge in screen points; `None` where the system does not tell (Wayland).
    #[serde(default)]
    pub y: Option<f32>,
    /// Inner width (when not maximized or fullscreen).
    pub width: f32,
    /// Inner height (when not maximized or fullscreen).
    pub height: f32,
    /// Whether it was maximized.
    pub maximized: bool,
    /// Whether it was fullscreen.
    #[serde(default)]
    pub fullscreen: bool,
}

impl WindowState {
    /// Whether the values make sense (finite, positive size, finite position if any).
    pub fn is_valid(self) -> bool {
        self.x.is_none_or(f32::is_finite)
            && self.y.is_none_or(f32::is_finite)
            && self.width.is_finite()
            && self.height.is_finite()
            && self.width > 0.0
            && self.height > 0.0
    }

    /// The size as egui takes it.
    pub fn size(self) -> [f32; 2] {
        [self.width, self.height]
    }

    /// The position as egui takes it, if known.
    pub fn position(self) -> Option<[f32; 2]> {
        Some([self.x?, self.y?])
    }

    /// The state to remember for a window as egui describes it, or `None` before its size
    /// is known. While it is maximized or fullscreen, the normal size and place from
    /// `previous` are kept, so leaving that mode after a restart gives them back.
    pub fn of_viewport(
        info: &egui::ViewportInfo,
        previous: Option<WindowState>,
    ) -> Option<WindowState> {
        let inner = info.inner_rect?;
        let maximized = info.maximized.unwrap_or(false);
        let fullscreen = info.fullscreen.unwrap_or(false);
        if (maximized || fullscreen)
            && let Some(previous) = previous
        {
            return Some(WindowState {
                maximized,
                fullscreen,
                ..previous
            });
        }
        let state = WindowState {
            x: info.outer_rect.map(|rect| rect.min.x),
            y: info.outer_rect.map(|rect| rect.min.y),
            width: inner.width(),
            height: inner.height(),
            maximized,
            fullscreen,
        };
        state.is_valid().then_some(state)
    }
}

/// Most bend (or whammy) presets kept, and the longest preset name.
pub const MAX_SHAPE_PRESETS: usize = 64;
const MAX_PRESET_NAME: usize = 64;

/// A bend or whammy shape the user saved as a preset in the shape editor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShapePreset {
    /// The name shown in the preset list.
    pub name: String,
    /// Whether the bend is a release (bend presets only).
    #[serde(default)]
    pub release: bool,
    /// The points as (position 0 to 12, value in quarter tones).
    pub points: Vec<(u8, i8)>,
}

impl ShapePreset {
    /// The points as the model takes them.
    pub fn bend_points(&self) -> Vec<gscore_model::BendPoint> {
        self.points
            .iter()
            .map(|&(position, value)| gscore_model::BendPoint { position, value })
            .collect()
    }

    /// Whether the name and the points are usable (a broken settings file can hold
    /// anything).
    fn is_valid(&self) -> bool {
        let name = self.name.trim();
        !name.is_empty()
            && name.chars().count() <= MAX_PRESET_NAME
            && gscore_model::WhammyShape::new(self.bend_points()).is_ok()
    }
}

/// The range a remembered panel width may have, and of the song grid's height.
const PANEL_WIDTH_RANGE: (f32, f32) = (200.0, 1200.0);
const GRID_HEIGHT_RANGE: (f32, f32) = (72.0, 2000.0);

/// A remembered size within `range`; anything that is not a number means "not chosen".
fn fit_panel(size: Option<f32>, (low, high): (f32, f32)) -> Option<f32> {
    size.filter(|size| size.is_finite())
        .map(|size| size.clamp(low, high))
}

/// The most string sound presets kept, and the longest name.
pub(crate) const MAX_STRING_PRESETS: usize = 100;
pub(crate) const MAX_STRING_PRESET_NAME: usize = 60;

/// The four kinds of modelled string, as dialed in.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StringSounds {
    pub nylon: StringSound,
    pub steel: StringSound,
    pub electric: StringSound,
    pub bass: StringSound,
}

impl Default for StringSounds {
    fn default() -> Self {
        let preset = |kind| StringSound::from(gscore_audio::default_string_model(kind));
        StringSounds {
            nylon: preset(gscore_play::StringKind::Nylon),
            steel: preset(gscore_play::StringKind::Steel),
            electric: preset(gscore_play::StringKind::Electric),
            bass: preset(gscore_play::StringKind::Bass),
        }
    }
}

impl StringSounds {
    /// The knobs of `kind`.
    pub fn get(&self, kind: gscore_play::StringKind) -> StringSound {
        match kind {
            gscore_play::StringKind::Nylon => self.nylon,
            gscore_play::StringKind::Steel => self.steel,
            gscore_play::StringKind::Electric => self.electric,
            gscore_play::StringKind::Bass => self.bass,
        }
        .for_kind(kind)
    }

    /// Sets the knobs of `kind`.
    pub fn set(&mut self, kind: gscore_play::StringKind, sound: StringSound) {
        match kind {
            gscore_play::StringKind::Nylon => self.nylon = sound,
            gscore_play::StringKind::Steel => self.steel = sound,
            gscore_play::StringKind::Electric => self.electric = sound,
            gscore_play::StringKind::Bass => self.bass = sound,
        }
    }
}

/// The most tunings kept.
pub(crate) const MAX_TUNINGS: usize = 200;

/// A tuning the user saved in the tuning window.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedTuning {
    /// Its name.
    pub name: String,
    /// The open strings from the lowest up, as MIDI pitches.
    pub pitches: Vec<u8>,
}

impl SavedTuning {
    /// Whether it can be chosen: named, with strings a track can have.
    fn is_usable(&self) -> bool {
        !self.name.trim().is_empty()
            && self.name.chars().count() <= gscore_model::MAX_TUNING_NAME
            && !self.name.chars().any(char::is_control)
            && (1..=gscore_model::MAX_STRINGS).contains(&self.pitches.len())
            && self.pitches.iter().all(|pitch| *pitch <= 127)
    }
}

/// How the stem export writes its files, as it was last set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StemSettings {
    /// One of [`gscore_audio::SAMPLE_RATES`].
    pub sample_rate: u32,
    /// Bits per sample: 16, 24 or 32 (floating point).
    pub bits: u16,
    /// Whether the mixer's reverb, chorus and compressor are in the tracks' files instead of
    /// in files of their own.
    pub wet: bool,
    /// Whether the mixer's volume and pan are in the files.
    pub mixer: bool,
    /// What the files are called (see [`gscore_audio::STEM_PATTERN_WORDS`]).
    pub pattern: String,
}

impl Default for StemSettings {
    fn default() -> Self {
        StemSettings {
            sample_rate: 48_000,
            bits: gscore_audio::WavDepth::Int24.bits(),
            wet: false,
            mixer: true,
            pattern: gscore_audio::STEM_PATTERN.to_owned(),
        }
    }
}

impl StemSettings {
    /// The samples' depth.
    pub fn depth(&self) -> gscore_audio::WavDepth {
        let mut depths = gscore_audio::WavDepth::ALL.into_iter();
        depths
            .find(|depth| depth.bits() == self.bits)
            .unwrap_or(gscore_audio::WavDepth::Int24)
    }

    /// The pattern in use: the usual one while the field is empty.
    pub fn pattern(&self) -> &str {
        if self.pattern.trim().is_empty() {
            gscore_audio::STEM_PATTERN
        } else {
            &self.pattern
        }
    }

    /// Puts values an edited file may have back into range.
    fn sanitize(&mut self) {
        if !gscore_audio::SAMPLE_RATES.contains(&self.sample_rate) {
            self.sample_rate = StemSettings::default().sample_rate;
        }
        self.bits = self.depth().bits();
    }
}

/// How a MIDI file was imported: opened again, it is proposed to the user, and a tab from
/// last time comes back so.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MidiImported {
    /// The file.
    pub path: PathBuf,
    /// What was chosen.
    pub choices: gscore_io::MidiChoices,
}

/// Where the cursor was and what was selected in a file when it was last open, so opening
/// it again returns there. Guitar Pro files have no field for this, so it lives with the
/// app's settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FilePosition {
    /// The file, as the platform spelled it when it was opened.
    pub path: PathBuf,
    /// The cursor's track.
    pub track: usize,
    /// The cursor's staff of that track (0 for most tracks).
    pub staff: usize,
    /// The cursor's measure.
    pub measure: usize,
    /// The cursor's voice.
    pub voice: usize,
    /// The cursor's beat.
    pub beat: usize,
    /// The cursor's string, 1 = highest.
    pub string: u8,
    /// The track the tab showed (the cursor's, unless another was chosen).
    pub shown_track: usize,
    /// Which tracks the score showed.
    #[serde(skip_serializing_if = "FileScore::is_one")]
    pub score: FileScore,
    /// The selected beats or measures, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selection: Option<FileSelection>,
}

impl Default for FilePosition {
    fn default() -> Self {
        FilePosition {
            path: PathBuf::new(),
            track: 0,
            staff: 0,
            measure: 0,
            voice: 0,
            beat: 0,
            string: 1,
            shown_track: 0,
            score: FileScore::One,
            selection: None,
        }
    }
}

/// Which tracks a file's score showed, as the settings keep it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FileScore {
    /// The cursor's track alone.
    #[default]
    One,
    /// All tracks.
    All,
    /// One of the song's score views, by its name: its place in the list can change.
    View {
        /// The view's name.
        name: String,
    },
}

impl FileScore {
    fn is_one(&self) -> bool {
        *self == FileScore::One
    }
}

/// A selection as the settings keep it (the editor's own types are not serializable).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FileSelection {
    /// A range of whole beats in one track and voice.
    Beats {
        /// The track.
        track: usize,
        /// Which staff of it.
        staff: usize,
        /// The voice.
        voice: usize,
        /// Where the selection started.
        anchor_measure: usize,
        /// The beat the selection started at.
        anchor_beat: usize,
        /// Where it ends now.
        focus_measure: usize,
        /// The beat it ends at now.
        focus_beat: usize,
    },
    /// A range of whole measures, in one track or in every track.
    Measures {
        /// Where the selection started.
        anchor: usize,
        /// Where it ends now.
        focus: usize,
        /// The one selected track, or `None` for every track.
        track: Option<usize>,
    },
}

/// Everything the app remembers between runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Light or dark.
    pub theme: crate::state::ThemeChoice,
    /// The music font's id (`bravura`, `petaluma` or `leland`); `bravura` if this build does
    /// not bundle it.
    pub music_font: String,
    /// How much room the notes get ([`gscore_layout::NoteSpacing::id`]), in every song.
    pub note_spacing: String,
    /// Zoom factor; 1 is normal.
    pub zoom: f32,
    /// Size of the whole interface (menus, panels, icons); 1 is normal.
    pub interface_zoom: f32,
    /// Whether the song grid (bottom panel) is shown.
    pub show_track_grid: bool,
    /// Whether the bottom panel shows the mixer instead of the measure grid.
    pub grid_mixer: bool,
    /// How wide the song grid's measures are drawn (1 is normal).
    pub grid_zoom: f32,
    /// Whether the track panel (right panel) is shown.
    pub show_track_panel: bool,
    /// Whether the edit palette (left panel) is shown.
    pub show_edit_panel: bool,
    /// Whether the sync strip is shown (off at first; it can be opened for any song, with
    /// or without a linked recording).
    pub show_sync_strip: bool,
    /// How the score fills the window: pages or an endless surface, vertical or horizontal.
    pub score_view: crate::state::ScoreView,
    /// The old on/off page switch from settings files written before the view modes. Only
    /// read; `None` once this version has saved the file.
    #[serde(rename = "page_view", default, skip_serializing_if = "Option::is_none")]
    pub legacy_page_view: Option<bool>,
    /// With several tracks shown, whether empty staves are left out of a line (on by
    /// default). The key is new: the old `hide_empty_staves` held the old default (off) for
    /// everyone who never chose, so it is not read.
    #[serde(rename = "empty_staves_hidden")]
    pub hide_empty_staves: bool,
    /// Whether runs of rests are written as multi-bar rests (on by default).
    pub multi_bar_rests: bool,
    /// Show the colors behind highlighted beats and notes.
    pub highlights: bool,
    /// The song grid's track column width, as dragged.
    pub grid_track_column: f32,
    /// Height the song grid was dragged to; `None`: it follows the number of tracks. (The
    /// key is new: the old `grid_height_chosen` held whatever the panel happened to be.)
    pub grid_height_chosen: Option<f32>,
    /// The track count `grid_height_chosen` was dragged for. A song with another count
    /// opens at its fitting height instead, so one song's tall grid does not make the
    /// next song's panel too large. `None`: no height was dragged (or it predates this).
    pub grid_height_tracks: Option<usize>,
    /// Height the mixer view was dragged to; `None` uses its default.
    pub mixer_height_chosen: Option<f32>,
    /// Height the recording's sync strip was dragged to; `None` uses its default.
    pub sync_strip_height_chosen: Option<f32>,
    /// Width of the track panel, as last dragged.
    pub track_panel_width: Option<f32>,
    /// Width of the edit palette, as last dragged.
    pub edit_panel_width: Option<f32>,
    /// The window's last position and size.
    pub window: Option<WindowState>,
    /// Recently opened files, newest first; pinned files are kept in `pinned_recent_files`
    /// and do not count towards [`MAX_RECENT_FILES`].
    pub recent_files: Vec<PathBuf>,
    /// Recent files pinned to the top of the list, in the order they were pinned.
    pub pinned_recent_files: Vec<PathBuf>,
    /// What was last run from the command palette, newest first: "line bend 1/4".
    pub recent_commands: Vec<String>,
    /// Reopen the tabs that were open last time at startup (on by default).
    pub reopen_last_file: bool,
    /// Save each song that has a `.gp` file to it once it has had unsaved changes for
    /// [`Self::save_automatically_minutes`] (off by default; the desktop only).
    pub save_automatically: bool,
    /// After how many minutes of unsaved changes a song is saved automatically (1 to 120).
    /// Not the crash recovery's [`Self::autosave_seconds`], which never writes the song's
    /// file.
    pub save_automatically_minutes: u32,
    /// The files of the tabs that were open, in order (reopened at startup).
    pub open_files: Vec<PathBuf>,
    /// The file of the tab that was active when they were saved, if any.
    pub active_file: Option<PathBuf>,
    /// Where the cursor and selection were in files opened before, newest first.
    pub file_positions: Vec<FilePosition>,
    /// The user's own tunings, by name.
    pub tunings: Vec<SavedTuning>,
    /// How MIDI files were imported, the newest first.
    pub midi_imports: Vec<MidiImported>,
    /// The note tools (fretboard, keyboard, drum map) open when the app closed, and where.
    pub note_tools: Vec<NoteToolState>,
    /// The fretboard is drawn for a left-handed player (the nut at the right).
    pub fretboard_left_handed: bool,
    /// Which notes the fretboard shows besides the cursor's beat.
    pub fretboard_notes: FretboardNotes,
    /// The file to reopen at startup (written for older versions; see `open_files`).
    pub last_file: Option<PathBuf>,
    /// The shortcuts changed in the shortcut editor: each changed action with all of its
    /// keys (`craft-keymap` overrides, a list of `{ command, keys }`). Only changed actions
    /// are stored, so built-in shortcuts added later still reach the user.
    #[serde(with = "gscore_edit::overrides_list")]
    pub shortcuts: Overrides,
    /// Whether a fret typed into the score is played back at once.
    pub audition_notes: bool,
    /// Whether a typed fret that a second digit may still change (1 and 2 on a 24-fret
    /// neck) is heard only once it is complete, instead of digit by digit.
    pub wait_for_whole_frets: bool,
    /// Whether every other row of the song grid has a lighter background (off by default).
    pub grid_stripes: bool,
    /// Whether stopping playback puts the cursor (and selection) back where playback
    /// started (the song's end always does).
    pub return_on_stop: bool,
    /// Whether the playing cursor glides from note to note instead of jumping.
    pub flowing_cursor: bool,
    /// The practice view for phones and tablets: `auto` (in the browser on a narrow
    /// screen), `on` or `off`. Anything else counts as `auto`.
    pub practice_view: String,
    /// The score's zoom in the practice view (its own, so a pinch there leaves the
    /// editor's zoom alone).
    pub practice_zoom: f32,
    /// How much room the notes get in the practice view ([`gscore_layout::NoteSpacing::id`]),
    /// apart from the full interface's; empty until chosen: it suits the screen then.
    pub practice_note_spacing: String,
    /// Whether the browser keeps the screen on while a song plays (Screen Wake Lock).
    pub keep_screen_on: bool,
    /// Seconds between recovery snapshots; 0 means only by edit count.
    pub autosave_seconds: u64,
    /// The metronome's volume, 0 to 1.
    pub metronome_volume: f32,
    /// The built-in synthesizer's click sound (`wood`, `beep` or `cowbell`).
    pub click_sound: String,
    /// Whether the metronome switch was on (kept for the next start).
    pub metronome: bool,
    /// Whether the count-in switch was on (kept for the next start).
    pub count_in: bool,
    /// How many bars the count-in clicks (1 to 4).
    pub count_in_bars: u8,
    /// The count-in clicks half a bar instead.
    pub count_in_half: bool,
    /// The count-in clicks quarter notes in 4/4, whatever the song's time signature is.
    pub count_in_four_four: bool,
    /// Whether a looped selection is counted in again each time it starts over.
    pub count_in_loops: bool,
    /// Whether the metronome (during a count-in: the count-in) icon brightens on the beat.
    pub blink_on_beat: bool,
    /// Whether exported images (PNG) have no paper behind the notes.
    pub transparent_images: bool,
    /// How stems are exported.
    pub stems: StemSettings,
    /// Playback speed relative to the written tempo (0.25 to 1.5).
    pub playback_speed: f32,
    /// Whether the speed trainer raises the speed after every few loop passes.
    pub speed_trainer_enabled: bool,
    /// Loop passes between two speed steps.
    pub speed_trainer_every: u8,
    /// How much faster each step is, in percent.
    pub speed_trainer_step: u8,
    /// The top speed the trainer works up to (within the playback speed's range).
    pub speed_trainer_target: f32,
    /// The SoundFont chosen for the built-in synthesizer, if any.
    pub soundfont_path: Option<PathBuf>,
    /// Whether playback prefers the built-in synthesizer over MIDI output.
    pub prefer_synth: bool,
    /// Whether the built-in synthesizer plays guitar and bass tracks with the modelled
    /// strings instead of the SoundFont (experimental, M22).
    pub modelled_guitars: bool,
    /// Whether sound chains may hold plugins (CLAP and later VST3; M24; desktop only).
    /// The key stays `plugins` so settings files from the CLAP-only days load unchanged.
    pub plugins: bool,
    /// Whether every song plays at about the same loudness (Settings › Audio I/O, off by
    /// default; desktop only): its measured loudness sets a playback and export gain. Off
    /// by default since its gain changed while a song played; stored under a new key, so
    /// the `auto_loudness` an older settings file turned on is left behind.
    #[serde(rename = "even_out_loudness")]
    pub auto_loudness: bool,
    /// Folders the user added to look for plugins in, one list for every format: searched
    /// before the standard folders (CLAP's, and VST3's once VST3 is hosted).
    pub plugin_folders: Vec<PathBuf>,
    /// Plugins the user hid from the plugin chooser, as `library#id` (they stay installed
    /// and a block that already holds one keeps playing it).
    pub hidden_plugins: Vec<String>,
    /// Plugin libraries not opened again after they crashed or stopped answering while
    /// being scanned (the Found plugins window can allow one again).
    pub blocked_plugin_libraries: Vec<PathBuf>,
    /// The folder the last file or folder dialog ended in, so the next one starts there.
    pub last_dialog_dir: Option<PathBuf>,
    /// The printer last printed on, chosen again in the print window.
    pub printer: Option<String>,
    /// The sample rate the built-in synthesizer asks the device for (and WAV export uses);
    /// `None`: the device's own.
    pub sample_rate: Option<u32>,
    /// The audio output the built-in synthesizer and the tuner play through
    /// (`gscore_audio::OutputDevice`'s id); `None`: the system's default.
    pub output_device: Option<String>,
    /// That output's name when it was chosen, shown while it is not connected.
    pub output_device_name: Option<String>,
    /// Local input preferences. Opening the desktop tuner starts listening muted.
    pub audio_input: crate::AudioInputSettings,
    /// The interface channels of the songs' hardware loops (Send blocks, M32).
    pub hardware_loops: crate::HardwareLoops,
    /// Tuner corrections in cents, keyed by the ordered open-string MIDI pitches.
    pub tuner_offsets: std::collections::BTreeMap<String, Vec<f32>>,
    /// Independent reference-tone corrections by tuning and MIDI note.
    pub tuner_references: std::collections::BTreeMap<String, f32>,
    /// How each kind of modelled string sounds (the Sound chain window's strings).
    pub string_sounds: StringSounds,
    /// Chains (with their string sound) saved under a name, by the Sound chain window.
    pub string_presets: Vec<ChainPreset>,
    /// The tones set for the parts of a drum kit (kick, snare, ...), local to this
    /// machine: every drum track's parts play them.
    pub drum_parts: Vec<DrumPartTone>,
    /// Drum kits with their whole mix, saved under a name by the Sound chain window.
    pub drum_presets: Vec<DrumPreset>,
    /// The effect chain after each kind of modelled string (the "Sound chain" window).
    pub string_chains: crate::chain_settings::StringChains,
    /// The mixer's reverb bus.
    pub reverb_bus: ReverbBus,
    /// The mixer's compressor bus (parallel compression).
    pub compressor_bus: CompressorBus,
    /// The mixer's chorus bus (the tracks' Chorus values).
    pub chorus_bus: ChorusBus,
    /// The master's effect chain when the song has none of its own (empty: none).
    pub master_chain: crate::chain_settings::ChainSetting,
    /// The MIDI port chosen, if any.
    pub midi_port: Option<String>,
    /// The user's own MIDI device (an amp, a modeller, a pedalboard) the song's MIDI messages
    /// go to, if any.
    pub midi_device_port: Option<String>,
    /// The MIDI input notes are entered from in step entry (M23), if any.
    pub midi_input_port: Option<String>,
    /// The one channel (1 to 16) whose notes are taken; `None`: every channel.
    pub midi_input_channel: Option<u8>,
    /// Whether the input is a MIDI guitar in mono mode (one channel per string), whose
    /// notes are entered on their own string and fret.
    pub midi_guitar: bool,
    /// The channel (1 to 16) of a MIDI guitar's string 1; the next strings follow.
    pub midi_guitar_first_channel: u8,
    /// Whether incoming notes are heard at once through the track's sound.
    pub midi_monitor: bool,
    /// Bend shapes saved as presets in the bend editor.
    pub bend_presets: Vec<ShapePreset>,
    /// The chord window writes names in jazz symbols (CΔ, C-7).
    pub jazz_chords: bool,
    /// The track's chords beside the chord window are folded away.
    pub chords_folded: bool,
    /// Whammy shapes saved as presets in the whammy editor.
    pub whammy_presets: Vec<ShapePreset>,
    /// Whether the app looks for a new version once a day; `None` until the user was
    /// asked (at the first start of a desktop build). Help › Check for updates always works.
    pub check_for_updates: Option<bool>,
    /// When the last automatic update check ran, in seconds since 1970.
    pub update_checked_at: Option<u64>,
    /// A release the user chose to skip (its tag); automatic checks do not offer it again.
    pub skipped_update: Option<String>,
    /// Whether the update window offers "Download and replace" for a copy the app may
    /// replace (an AppImage, an extracted folder, a macOS bundle the user owns). Off: the
    /// window only opens the release page, as before 2026-12-09.
    pub install_updates: bool,
    /// Whether the update check also offers pre-releases (off: only full releases, as
    /// GitHub's "latest release" names them). Desktop only.
    pub update_pre_releases: bool,
    /// Whether the app keeps its entry in the Linux applications menu; `None` until the
    /// user was asked (at the first start of a Linux release build).
    pub desktop_entry: Option<bool>,
    /// Whether Guitar Pro files open with GuitarScore (a file association for the user
    /// only, written by the app; Settings › Editor, off by default).
    pub file_association: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: crate::state::ThemeChoice::Light,
            music_font: gscore_layout::MusicFontChoice::Bravura.id().to_owned(),
            note_spacing: gscore_layout::NoteSpacing::Normal.id().to_owned(),
            zoom: 1.0,
            interface_zoom: 1.0,
            show_track_grid: true,
            grid_mixer: false,
            grid_zoom: 1.0,
            show_track_panel: true,
            show_edit_panel: true,
            show_sync_strip: false,
            score_view: crate::state::ScoreView::PageVertical,
            legacy_page_view: None,
            hide_empty_staves: true,
            multi_bar_rests: true,
            highlights: true,
            grid_track_column: crate::state::GRID_TRACK_COLUMN,
            grid_height_chosen: None,
            grid_height_tracks: None,
            mixer_height_chosen: None,
            sync_strip_height_chosen: None,
            track_panel_width: None,
            edit_panel_width: None,
            window: None,
            recent_files: Vec::new(),
            pinned_recent_files: Vec::new(),
            recent_commands: Vec::new(),
            reopen_last_file: true,
            save_automatically: false,
            save_automatically_minutes: 10,
            open_files: Vec::new(),
            active_file: None,
            file_positions: Vec::new(),
            tunings: Vec::new(),
            midi_imports: Vec::new(),
            note_tools: Vec::new(),
            fretboard_left_handed: false,
            fretboard_notes: FretboardNotes::Beat,
            last_file: None,
            shortcuts: Overrides::default(),
            audition_notes: true,
            wait_for_whole_frets: true,
            grid_stripes: false,
            return_on_stop: true,
            flowing_cursor: true,
            practice_view: "auto".to_owned(),
            practice_zoom: 1.0,
            practice_note_spacing: String::new(),
            keep_screen_on: true,
            autosave_seconds: DEFAULT_AUTOSAVE_SECONDS,
            metronome_volume: 1.0,
            click_sound: gscore_play::ClickSound::default().id().to_owned(),
            metronome: false,
            count_in: false,
            count_in_bars: 1,
            count_in_half: false,
            count_in_four_four: false,
            count_in_loops: false,
            blink_on_beat: true,
            transparent_images: false,
            stems: StemSettings::default(),
            playback_speed: 1.0,
            speed_trainer_enabled: false,
            speed_trainer_every: 2,
            speed_trainer_step: 5,
            speed_trainer_target: 1.0,
            soundfont_path: None,
            prefer_synth: true,
            modelled_guitars: true,
            plugins: true,
            auto_loudness: false,
            plugin_folders: Vec::new(),
            hidden_plugins: Vec::new(),
            blocked_plugin_libraries: Vec::new(),
            last_dialog_dir: None,
            printer: None,
            sample_rate: None,
            output_device: None,
            output_device_name: None,
            audio_input: crate::AudioInputSettings::default(),
            hardware_loops: crate::HardwareLoops::new(),
            tuner_offsets: Default::default(),
            tuner_references: Default::default(),
            string_sounds: StringSounds::default(),
            string_chains: crate::chain_settings::StringChains::default(),
            reverb_bus: ReverbBus::default(),
            compressor_bus: CompressorBus::default(),
            chorus_bus: ChorusBus::default(),
            master_chain: crate::chain_settings::default_master_chain(),
            string_presets: Vec::new(),
            drum_presets: Vec::new(),
            drum_parts: Vec::new(),
            midi_port: None,
            midi_device_port: None,
            midi_input_port: None,
            midi_input_channel: None,
            midi_guitar: false,
            midi_guitar_first_channel: 1,
            midi_monitor: true,
            bend_presets: Vec::new(),
            jazz_chords: false,
            chords_folded: false,
            whammy_presets: Vec::new(),
            check_for_updates: None,
            update_checked_at: None,
            skipped_update: None,
            install_updates: true,
            update_pre_releases: false,
            desktop_entry: None,
            file_association: false,
        }
    }
}

impl Settings {
    /// Settings that show `view`.
    pub fn from_view(view: &ViewState) -> Self {
        let mut settings = Settings::default();
        settings.update_from_view(view);
        settings
    }

    /// Takes the view state's theme, zoom and panel visibility.
    pub fn update_from_view(&mut self, view: &ViewState) {
        self.theme = view.theme;
        self.music_font = view.music_font.id().to_owned();
        self.note_spacing = view.note_spacing.id().to_owned();
        self.zoom = view.zoom();
        self.interface_zoom = view.interface_zoom();
        self.show_track_grid = view.show_track_grid;
        self.grid_mixer = view.grid_mixer;
        self.grid_zoom = view.grid_zoom;
        self.show_track_panel = view.show_track_panel;
        self.show_edit_panel = view.show_edit_panel;
        self.show_sync_strip = view.show_sync_strip;
        self.score_view = view.score_view;
        self.legacy_page_view = None;
        self.hide_empty_staves = view.hide_empty_staves;
        self.multi_bar_rests = view.multi_bar_rests;
        self.highlights = view.highlights;
        self.grid_track_column = view.grid_track_column();
    }

    /// Applies the stored theme, zoom and panel visibility to `view`.
    pub fn apply_to_view(&self, view: &mut ViewState) {
        view.theme = self.theme;
        view.music_font = gscore_layout::MusicFontChoice::from_id(&self.music_font);
        view.note_spacing = gscore_layout::NoteSpacing::from_id(&self.note_spacing);
        view.set_zoom(self.zoom);
        view.set_interface_zoom(self.interface_zoom);
        view.show_track_grid = self.show_track_grid;
        view.grid_mixer = self.grid_mixer;
        view.set_grid_zoom(self.grid_zoom);
        view.show_track_panel = self.show_track_panel;
        view.show_edit_panel = self.show_edit_panel;
        view.show_sync_strip = self.show_sync_strip;
        view.score_view = match self.legacy_page_view {
            Some(false) => crate::state::ScoreView::ScreenVertical,
            _ => self.score_view,
        };
        view.hide_empty_staves = self.hide_empty_staves;
        view.multi_bar_rests = self.multi_bar_rests;
        view.highlights = self.highlights;
        view.set_grid_track_column(self.grid_track_column);
    }

    /// Where `path` was left when it was last open, if it was opened before.
    pub fn position_for(&self, path: &Path) -> Option<&FilePosition> {
        self.file_positions
            .iter()
            .find(|position| same_file(&position.path, path))
    }

    /// How the MIDI file `path` was imported last time, if it was.
    pub fn midi_choices(&self, path: &Path) -> Option<&gscore_io::MidiChoices> {
        let mut imports = self.midi_imports.iter();
        let import = imports.find(|import| same_file(&import.path, path));
        import.map(|import| &import.choices)
    }

    /// Remembers how the MIDI file `path` was imported.
    pub fn remember_midi_choices(&mut self, path: PathBuf, choices: gscore_io::MidiChoices) {
        self.midi_imports
            .retain(|import| !same_file(&import.path, &path));
        self.midi_imports.insert(0, MidiImported { path, choices });
        self.midi_imports.truncate(MAX_FILE_POSITIONS);
    }

    /// Remembers `position` as the newest, replacing the older one for the same file.
    pub fn remember_position(&mut self, position: FilePosition) {
        self.file_positions
            .retain(|stored| !same_file(&stored.path, &position.path));
        self.file_positions.insert(0, position);
        self.file_positions.truncate(MAX_FILE_POSITIONS);
    }

    /// Puts `command` first in the command palette's recent ones, without duplicates.
    pub fn add_recent_command(&mut self, command: String) {
        self.recent_commands.retain(|recent| *recent != command);
        self.recent_commands.insert(0, command);
        self.recent_commands.truncate(MAX_RECENT_COMMANDS);
    }

    /// Puts `path` first in the recent files, without duplicates. A pinned file stays
    /// pinned where it is.
    pub fn add_recent(&mut self, path: PathBuf) {
        if self.pinned_recent_files.contains(&path) {
            self.recent_files.retain(|recent| recent != &path);
            return;
        }
        self.recent_files.retain(|recent| recent != &path);
        self.recent_files.insert(0, path);
        if gscore_play::ClickSound::from_id(&self.click_sound).is_none() {
            self.click_sound = gscore_play::ClickSound::default().id().to_owned();
        }
        self.count_in_bars = self.count_in_bars.clamp(1, gscore_play::MAX_COUNT_IN_BARS);
        self.recent_files.truncate(MAX_RECENT_FILES);
    }

    /// What the count-in counts.
    pub fn count_in_kind(&self) -> gscore_play::CountIn {
        gscore_play::CountIn {
            length: if self.count_in_half {
                gscore_play::CountInLength::Half
            } else {
                gscore_play::CountInLength::Bars(self.count_in_bars)
            },
            four_four: self.count_in_four_four,
        }
    }

    /// Keeps what the count-in counts.
    pub fn set_count_in_kind(&mut self, kind: gscore_play::CountIn) {
        self.count_in_bars = kind.length.bars();
        self.count_in_half = kind.length == gscore_play::CountInLength::Half;
        self.count_in_four_four = kind.four_four;
    }

    /// Whether `path` is pinned to the top of the recent files.
    pub fn is_recent_pinned(&self, path: &Path) -> bool {
        self.pinned_recent_files.iter().any(|pinned| pinned == path)
    }

    /// Pins `path` to the top of the recent files (at the end of the pinned ones), or
    /// unpins it and puts it back at the front of the others. At most
    /// [`MAX_PINNED_RECENT_FILES`] files stay pinned.
    pub fn set_recent_pinned(&mut self, path: &Path, pinned: bool) {
        if pinned {
            if self.is_recent_pinned(path)
                || self.pinned_recent_files.len() >= MAX_PINNED_RECENT_FILES
            {
                return;
            }
            self.recent_files.retain(|recent| recent != path);
            self.pinned_recent_files.push(path.to_path_buf());
        } else {
            if !self.is_recent_pinned(path) {
                return;
            }
            self.pinned_recent_files.retain(|pinned| pinned != path);
            self.recent_files.retain(|recent| recent != path);
            self.recent_files.insert(0, path.to_path_buf());
            self.recent_files.truncate(MAX_RECENT_FILES);
        }
    }

    /// The recent files as the app lists them: pinned ones first in pinned order, then
    /// the others, newest first.
    pub fn recent_songs(&self) -> Vec<PathBuf> {
        let mut songs = self.pinned_recent_files.clone();
        for path in &self.recent_files {
            if !self.pinned_recent_files.contains(path) {
                songs.push(path.clone());
            }
        }
        songs
    }

    /// Clears the recent files that are not pinned; pinned ones stay.
    pub fn clear_recent_files(&mut self) {
        self.recent_files.clear();
    }

    /// Whether there is any recent file, pinned or not.
    pub fn has_recent_files(&self) -> bool {
        !self.recent_files.is_empty() || !self.pinned_recent_files.is_empty()
    }

    /// How often the recovery journal writes a full snapshot.
    pub fn recovery_options(&self) -> RecoveryOptions {
        RecoveryOptions {
            snapshot_every: SNAPSHOT_EVERY,
            snapshot_interval: if self.autosave_seconds == 0 {
                Duration::ZERO
            } else {
                Duration::from_secs(self.autosave_seconds.min(24 * 60 * 60))
            },
        }
    }

    /// Stores the shortcuts of `keymap` that differ from the built-in keymap.
    pub fn store_shortcuts(&mut self, keymap: &Keymap) {
        self.shortcuts = keymap.overrides().clone();
    }

    /// Applies the stored shortcut changes to `keymap`. Unusable entries (an unknown
    /// action, a key that does not read or that the system takes) are skipped, the rest
    /// still apply; the error names what was skipped. They stay stored, for a newer build.
    pub fn apply_shortcuts(&self, keymap: &mut Keymap) -> Result<(), String> {
        keymap.set_overrides(self.shortcuts.clone());
        let problems = keymap.problems();
        if problems.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "Some stored shortcuts are not usable and were skipped: {}",
                problems.join("; ")
            ))
        }
    }

    /// Makes the loaded values safe: finite zoom and sizes, a sane autosave interval, and
    /// no nonsense window rectangles.
    pub fn sanitize(&mut self) {
        self.audio_input.sanitize();
        crate::hardware_loops::sanitize(&mut self.hardware_loops);
        self.tuner_references
            .retain(|key, cents| key.len() <= 36 && (-50.0..=50.0).contains(&*cents));
        self.tuner_offsets.retain(|key, values| {
            key.len() <= 32
                && (1..=8).contains(&values.len())
                && values.iter().all(|v| (-50.0..=50.0).contains(v))
        });
        // An id this build does not know, or a font it does not bundle (the browser's build
        // has Bravura only), falls back to Bravura.
        self.music_font = gscore_layout::MusicFontChoice::from_id(&self.music_font)
            .id()
            .to_owned();
        self.note_spacing = gscore_layout::NoteSpacing::from_id(&self.note_spacing)
            .id()
            .to_owned();
        if self
            .sample_rate
            .is_some_and(|rate| !crate::playback::SAMPLE_RATES.contains(&rate))
        {
            self.sample_rate = None;
        }
        self.stems.sanitize();
        if !self.zoom.is_finite() {
            self.zoom = 1.0;
        }
        self.zoom = self.zoom.clamp(ZOOM_RANGE.0, ZOOM_RANGE.1);
        // A step this build does not know counts as none chosen.
        if !gscore_layout::NoteSpacing::ALL
            .iter()
            .any(|step| step.id() == self.practice_note_spacing)
        {
            self.practice_note_spacing.clear();
        }
        if !self.practice_zoom.is_finite() {
            self.practice_zoom = 1.0;
        }
        self.practice_zoom = self.practice_zoom.clamp(ZOOM_RANGE.0, ZOOM_RANGE.1);
        if !self.grid_zoom.is_finite() {
            self.grid_zoom = 1.0;
        }
        self.grid_zoom = self.grid_zoom.clamp(
            crate::state::GRID_ZOOM_RANGE.0,
            crate::state::GRID_ZOOM_RANGE.1,
        );
        let mut view = ViewState::default();
        view.set_interface_zoom(self.interface_zoom);
        self.interface_zoom = view.interface_zoom();
        if let Some(height) = self.grid_height_chosen
            && !(height.is_finite() && height > 0.0)
        {
            self.grid_height_chosen = None;
        }
        if self.grid_height_chosen.is_none()
            || self.grid_height_tracks.is_none_or(|tracks| tracks == 0)
        {
            // A height without a track count (or a broken count) cannot be matched to a
            // song: let the grid open at its fitting height.
            self.grid_height_chosen = None;
            self.grid_height_tracks = None;
        }
        if let Some(height) = self.mixer_height_chosen
            && !(height.is_finite() && height > 0.0)
        {
            self.mixer_height_chosen = None;
        }
        if let Some(height) = self.sync_strip_height_chosen
            && !(height.is_finite() && height > 0.0)
        {
            self.sync_strip_height_chosen = None;
        }
        if let Some(width) = self.track_panel_width
            && !(width.is_finite() && width > 0.0)
        {
            self.track_panel_width = None;
        }
        if let Some(width) = self.edit_panel_width
            && !(width.is_finite() && width > 0.0)
        {
            self.edit_panel_width = None;
        }
        if self.window.is_some_and(|window| !window.is_valid()) {
            self.window = None;
        }
        self.save_automatically_minutes = self.save_automatically_minutes.clamp(1, 120);
        if self.autosave_seconds > 24 * 60 * 60 {
            self.autosave_seconds = DEFAULT_AUTOSAVE_SECONDS;
        }
        self.metronome_volume = if self.metronome_volume.is_finite() {
            self.metronome_volume.clamp(0.0, 1.0)
        } else {
            1.0
        };
        self.playback_speed = if self.playback_speed.is_finite() {
            self.playback_speed.clamp(
                crate::playback::SPEED_RANGE.0,
                crate::playback::SPEED_RANGE.1,
            )
        } else {
            1.0
        };
        let mut trainer = crate::playback::SpeedTrainer {
            enabled: self.speed_trainer_enabled,
            every: self.speed_trainer_every,
            step: self.speed_trainer_step,
            target: self.speed_trainer_target,
        };
        trainer.sanitize();
        self.speed_trainer_enabled = trainer.enabled;
        self.speed_trainer_every = trainer.every;
        self.speed_trainer_step = trainer.step;
        self.speed_trainer_target = trainer.target;
        self.pinned_recent_files
            .retain(|path| !path.as_os_str().is_empty());
        let mut pinned: Vec<PathBuf> = Vec::new();
        for path in std::mem::take(&mut self.pinned_recent_files) {
            if !pinned.contains(&path) && pinned.len() < MAX_PINNED_RECENT_FILES {
                pinned.push(path);
            }
        }
        self.pinned_recent_files = pinned;
        self.recent_files
            .retain(|path| !self.pinned_recent_files.contains(path));
        self.recent_files.truncate(MAX_RECENT_FILES);
        self.recent_commands.truncate(MAX_RECENT_COMMANDS);
        self.open_files.truncate(MAX_OPEN_FILES);
        self.tunings.retain(SavedTuning::is_usable);
        self.tunings.truncate(MAX_TUNINGS);
        // A broken path cannot be reopened anyway; a huge list would slow every start.
        self.midi_imports.truncate(MAX_FILE_POSITIONS);
        self.file_positions.truncate(MAX_FILE_POSITIONS);
        self.file_positions
            .retain(|position| !position.path.as_os_str().is_empty());
        // Plugin folders: no empty or repeated entries, and only a sane number of them.
        let mut folders: Vec<PathBuf> = Vec::new();
        for folder in std::mem::take(&mut self.plugin_folders) {
            if !folder.as_os_str().is_empty() && !folders.contains(&folder) {
                folders.push(folder);
            }
        }
        folders.truncate(MAX_PLUGIN_FOLDERS);
        self.plugin_folders = folders;
        // Hidden plugins: no empty or repeated keys, and only a sane number.
        let mut hidden: Vec<String> = Vec::new();
        for key in std::mem::take(&mut self.hidden_plugins) {
            if !key.is_empty() && key.len() <= 4096 && !hidden.contains(&key) {
                hidden.push(key);
            }
        }
        hidden.truncate(MAX_HIDDEN_PLUGINS);
        self.hidden_plugins = hidden;
        // Blocked libraries: the same cleaning as the folders.
        let mut blocked: Vec<PathBuf> = Vec::new();
        for library in std::mem::take(&mut self.blocked_plugin_libraries) {
            if !library.as_os_str().is_empty() && !blocked.contains(&library) {
                blocked.push(library);
            }
        }
        blocked.truncate(MAX_BLOCKED_PLUGINS);
        self.blocked_plugin_libraries = blocked;
        self.reverb_bus = std::mem::take(&mut self.reverb_bus).sanitized();
        self.compressor_bus = std::mem::take(&mut self.compressor_bus).sanitized();
        self.chorus_bus = std::mem::take(&mut self.chorus_bus).sanitized();
        // Panel sizes: a broken or huge value must not take the window over.
        self.track_panel_width = fit_panel(self.track_panel_width, PANEL_WIDTH_RANGE);
        self.edit_panel_width = fit_panel(self.edit_panel_width, PANEL_WIDTH_RANGE);
        self.grid_height_chosen = fit_panel(self.grid_height_chosen, GRID_HEIGHT_RANGE);
        self.mixer_height_chosen = fit_panel(self.mixer_height_chosen, GRID_HEIGHT_RANGE);
        for presets in [&mut self.bend_presets, &mut self.whammy_presets] {
            presets.retain(ShapePreset::is_valid);
            presets.truncate(MAX_SHAPE_PRESETS);
        }
        // Every chain's output level stays in range (a hand-edited file may hold
        // anything); the blocks' knobs are clamped when they reach the engine.
        self.master_chain.sanitize();
        for chain in [
            &mut self.string_chains.nylon,
            &mut self.string_chains.steel,
            &mut self.string_chains.electric,
            &mut self.string_chains.bass,
        ] {
            chain.sanitize();
        }
        for preset in &mut self.string_presets {
            preset.chain.sanitize();
            // A tone saved before a string knob existed gets the value it plays with (its
            // kind's), written into the file at the next save: it sounds the same, and it
            // keeps sounding so when the kind's defaults are fitted again.
            if let Some(kind) = kind_from_id(&preset.kind) {
                preset.sound = preset.sound.for_kind(kind);
            }
        }
        for part in &mut self.drum_parts {
            part.chain.sanitize();
        }
        for preset in &mut self.drum_presets {
            preset.sanitize();
        }
        self.drum_presets.retain(|preset| {
            !preset.name.trim().is_empty() && preset.name.len() <= MAX_STRING_PRESET_NAME
        });
        self.drum_presets.truncate(MAX_STRING_PRESETS);
        // Chain presets: a name and a known kind, most recent one per name.
        self.string_presets.retain(|preset| {
            !preset.name.trim().is_empty()
                && preset.name.len() <= MAX_STRING_PRESET_NAME
                && matches!(
                    preset.kind.as_str(),
                    "nylon" | "steel" | "electric" | "bass"
                )
        });
        self.string_presets.truncate(MAX_STRING_PRESETS);
        // Drum part tones: a known part, one per part.
        let mut parts = std::collections::BTreeSet::new();
        self.drum_parts
            .retain(|tone| tone.part().is_some_and(|part| parts.insert(part.index())));
    }
}

/// Whether `a` and `b` name the same file: the same spelling, or (where the file exists)
/// the same file once links and `..` are resolved.
pub(crate) fn same_file(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    matches!(
        (std::fs::canonicalize(a), std::fs::canonicalize(b)),
        (Ok(a), Ok(b)) if a == b
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::ThemeChoice;

    #[test]
    fn sounds_saved_before_the_palm_mute_knob_get_its_middle() {
        let mut sound = StringSound::from(gscore_audio::default_string_model(
            gscore_play::StringKind::Bass,
        ));
        sound.palm_mute = 0.9;
        let mut value = serde_json::to_value(sound).unwrap_or_default();
        assert!(
            value
                .as_object_mut()
                .and_then(|fields| fields.remove("palm_mute"))
                .is_some()
        );
        let older: StringSound = serde_json::from_value(value).unwrap_or_default();
        assert_eq!(older.palm_mute, 0.5);
        assert_eq!(older.model().palm_mute, 0.5);
        // A chosen amount is kept, and the model keeps it in range.
        assert_eq!(sound.model().palm_mute, 0.9);
        sound.palm_mute = 7.0;
        assert_eq!(sound.model().palm_mute, 1.0);
    }

    #[test]
    fn a_sound_saved_before_the_palm_bridge_plays_its_palm_mutes_as_it_did() {
        use gscore_play::StringKind;
        let sound = StringSound {
            bridge: 0.18,
            palm_bridge: None,
            ..StringSound::default()
        };
        // Its own bridge mix for them, for any kind (not the electric preset's 0.93).
        assert_eq!(sound.model().palm_bridge, 0.18);
        let filled = sound.for_kind(StringKind::Electric);
        assert_eq!(filled.palm_bridge, Some(0.18));
        // The electric preset's own, as the settings keep it.
        let electric = StringSound::from(gscore_audio::default_string_model(StringKind::Electric));
        assert_eq!(electric.palm_bridge, Some(0.93));
        assert_eq!(electric.model().palm_bridge, 0.93);
    }

    #[test]
    fn sounds_saved_before_the_second_pickup_get_their_kinds() {
        use gscore_play::StringKind;
        let text = serde_json::to_string(&StringSound::default()).unwrap_or_default();
        let mut value: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
        if let Some(sound) = value.as_object_mut() {
            for key in ["second_pickup", "pickup_blend", "fixed_spots"] {
                assert!(sound.remove(key).is_some(), "{key}");
            }
        }
        let older: StringSound = serde_json::from_value(value).unwrap_or_default();
        // Without a kind: one pickup, spots moving with the fret (as they played).
        assert_eq!(older.model().pickup_blend, 0.0);
        assert!(!older.model().fixed_spots);
        // For a kind, its preset's: the bass has both pickups and fixed spots.
        for kind in [StringKind::Electric, StringKind::Bass] {
            let preset = gscore_audio::default_string_model(kind);
            let model = older.for_kind(kind).model();
            assert_eq!(model.second_pickup, preset.second_pickup, "{kind:?}");
            assert_eq!(model.pickup_blend, preset.pickup_blend, "{kind:?}");
            assert_eq!(model.fixed_spots, preset.fixed_spots, "{kind:?}");
        }
        let bass = gscore_audio::default_string_model(StringKind::Bass);
        assert!(bass.fixed_spots && bass.pickup_blend > 0.0);
    }

    #[test]
    fn sounds_saved_before_recorded_plucks_get_their_kinds() {
        use gscore_guitar::PluckStyle;
        use gscore_play::StringKind;
        let text = serde_json::to_string(&StringSound::default()).unwrap_or_default();
        let mut value: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
        if let Some(sound) = value.as_object_mut() {
            assert!(sound.remove("pluck").is_some());
        }
        let older: StringSound = serde_json::from_value(value).unwrap_or_default();
        // Without a kind: the computed strike, as it played.
        assert_eq!(older.model().pluck, PluckStyle::Computed);
        // For a kind, its preset's: every kind plucks with recorded plucks (the nylon
        // with the fingers since its fit, 2026-12-01).
        for (kind, style) in [
            (StringKind::Nylon, PluckStyle::Finger),
            (StringKind::Steel, PluckStyle::Pick),
            (StringKind::Electric, PluckStyle::Pick),
            (StringKind::Bass, PluckStyle::Finger),
        ] {
            assert_eq!(older.for_kind(kind).model().pluck, style, "{kind:?}");
        }
        // A choice saved stays.
        let pick = StringSound {
            pluck: Some(PluckSetting::Pick),
            ..older
        };
        let text = serde_json::to_string(&pick).unwrap_or_default();
        assert!(text.contains("\"pluck\":\"pick\""), "{text}");
        let back: StringSound = serde_json::from_str(&text).unwrap_or_default();
        assert_eq!(
            back.for_kind(StringKind::Bass).model().pluck,
            PluckStyle::Pick
        );
    }

    #[test]
    fn sounds_saved_before_the_inharmonicity_get_their_kinds() {
        use gscore_play::StringKind;
        let text = serde_json::to_string(&StringSound::default()).unwrap_or_default();
        let mut value: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
        if let Some(sound) = value.as_object_mut() {
            assert!(sound.remove("inharmonicity").is_some());
            assert!(sound.remove("fretted_sustain").is_some());
            assert!(sound.remove("treble_corner").is_some());
        }
        let older: StringSound = serde_json::from_value(value).unwrap_or_default();
        assert_eq!(older.inharmonicity, None);
        // Without a kind the model leaves them out: no inharmonicity, every note as long.
        assert_eq!(older.model().inharmonicity, 0.0);
        assert_eq!(older.model().fretted_sustain, 1.0);
        assert_eq!(older.model().treble_corner, 0.0);
        // For a kind, its preset's.
        for kind in [StringKind::Electric, StringKind::Bass] {
            let preset = gscore_audio::default_string_model(kind);
            let model = older.for_kind(kind).model();
            assert_eq!(model.inharmonicity, preset.inharmonicity, "{kind:?}");
            assert_eq!(model.fretted_sustain, preset.fretted_sustain, "{kind:?}");
            assert_eq!(model.treble_corner, preset.treble_corner, "{kind:?}");
        }
        // A chosen value is kept.
        let mut chosen = older;
        chosen.inharmonicity = Some(3e-4);
        assert_eq!(
            chosen.for_kind(StringKind::Electric).inharmonicity,
            Some(3e-4)
        );
    }

    #[test]
    fn sounds_saved_before_pickups_get_their_kinds_pickup() {
        use gscore_play::StringKind;
        let mut sounds = StringSounds::default();
        sounds.steel.level = 0.3;
        let text = serde_json::to_string(&sounds).unwrap_or_default();
        // An older settings file: no pickup in any sound.
        let mut value: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
        for kind in ["nylon", "steel", "electric", "bass"] {
            if let Some(sound) = value.get_mut(kind).and_then(|v| v.as_object_mut()) {
                assert!(sound.remove("pickup").is_some(), "{kind}");
                sound.remove("pickup_position");
            }
        }
        let older: StringSounds = serde_json::from_value(value).unwrap_or_default();
        assert_eq!(older.steel.level, 0.3, "read");
        assert_eq!(older.get(StringKind::Steel).pickup, PickupSetting::None);
        // The bass has humbuckers since its fit (2026-11-28).
        assert_eq!(older.get(StringKind::Bass).pickup, PickupSetting::Humbucker);
        let electric = older.get(StringKind::Electric);
        assert_eq!(electric.pickup, PickupSetting::Humbucker);
        assert_eq!(
            electric.model().pickup_position,
            gscore_guitar::pickup_positions::BRIDGE
        );
        // A chosen pickup is kept, also "none" on an electric.
        let mut chosen = sounds.electric;
        chosen.pickup = PickupSetting::None;
        assert_eq!(
            chosen.for_kind(StringKind::Electric).pickup,
            PickupSetting::None
        );
    }

    #[test]
    fn the_reverb_bus_runs_a_reverb_or_a_room_all_wet() {
        use crate::chain_settings::BlockChoice;

        let mut bus = ReverbBus::default();
        assert_eq!(bus.block.choice, BlockChoice::Reverb);
        // Only a reverb, a room or nothing; a cabinet is not a reverb.
        bus.block.choice = BlockChoice::Cabinet;
        assert_eq!(bus.clone().sanitized().block.choice, BlockChoice::Reverb);
        // All wet, whatever the block says, and the level in its range.
        bus.block.choice = BlockChoice::Room;
        bus.block.mix = 0.3;
        bus.level = 200;
        let clean = bus.sanitized();
        assert!((clean.block.mix - 1.0).abs() < 1e-6);
        assert_eq!(clean.level, 127);
        assert_eq!(clean.block.choice, BlockChoice::Room);
    }

    #[test]
    fn the_chorus_bus_runs_a_chorus_all_wet() {
        use crate::chain_settings::BlockChoice;

        let mut bus = ChorusBus::default();
        assert_eq!(bus.block.choice, BlockChoice::Chorus);
        // Only a chorus or nothing; a compressor is not a chorus.
        bus.block.choice = BlockChoice::Compressor;
        assert_eq!(bus.clone().sanitized().block.choice, BlockChoice::Chorus);
        // All wet, whatever the block says, and the level in its range.
        bus.block.choice = BlockChoice::Chorus;
        bus.block.mix = 0.2;
        bus.level = 200;
        let clean = bus.sanitized();
        assert!((clean.block.mix - 1.0).abs() < 1e-6);
        assert_eq!(clean.level, 127);
    }

    #[test]
    fn an_older_files_per_program_tones_are_ignored() {
        let mut value = serde_json::to_value(Settings::default()).unwrap_or_default();
        if let Some(object) = value.as_object_mut() {
            object.insert(
                "preset_tones".to_owned(),
                serde_json::json!([{ "program": 28, "kind": "electric", "sound": {} }]),
            );
        }
        let older: Settings = serde_json::from_value(value).unwrap_or_default();
        assert_eq!(older, Settings::default());
        let text = serde_json::to_string(&older).unwrap_or_default();
        assert!(!text.contains("preset_tones"), "{text}");
    }

    #[test]
    fn recent_files_are_unique_and_bounded() {
        let mut settings = Settings::default();
        for index in 0..MAX_RECENT_FILES.saturating_add(5) {
            settings.add_recent(PathBuf::from(format!("song{index}.gp")));
        }
        assert_eq!(settings.recent_files.len(), MAX_RECENT_FILES);
        assert_eq!(
            settings.recent_files[0],
            PathBuf::from(format!("song{}.gp", MAX_RECENT_FILES.saturating_add(4)))
        );
        let oldest = settings.recent_files[0].clone();
        settings.add_recent(oldest.clone());
        assert_eq!(settings.recent_files[0], oldest);
        assert_eq!(
            settings
                .recent_files
                .iter()
                .filter(|path| **path == oldest)
                .count(),
            1
        );
    }

    #[test]
    fn pinned_recent_files_come_first_in_pinned_order_and_others_newest_first() {
        let mut settings = Settings::default();
        let a = PathBuf::from("/songs/a.gp");
        let b = PathBuf::from("/songs/b.gp");
        let c = PathBuf::from("/songs/c.gp");
        settings.add_recent(a.clone());
        settings.add_recent(b.clone());
        settings.add_recent(c.clone());
        settings.set_recent_pinned(&a, true);
        settings.set_recent_pinned(&c, true);
        // Pinned in the order they were pinned, even if one is opened again.
        settings.add_recent(a.clone());
        assert_eq!(
            settings.recent_songs(),
            vec![a.clone(), c.clone(), b.clone()]
        );
        assert!(!settings.recent_files.contains(&a));
        // Unpinning lets it go to the front of the others.
        settings.set_recent_pinned(&c, false);
        assert_eq!(
            settings.recent_songs(),
            vec![a.clone(), c.clone(), b.clone()]
        );
        assert_eq!(settings.recent_files, vec![c, b]);
    }

    #[test]
    fn clearing_recent_files_keeps_the_pinned_ones() {
        let mut settings = Settings::default();
        let pinned = PathBuf::from("/songs/pinned.gp");
        let recent = PathBuf::from("/songs/recent.gp");
        settings.add_recent(pinned.clone());
        settings.add_recent(recent.clone());
        settings.set_recent_pinned(&pinned, true);
        settings.clear_recent_files();
        assert_eq!(settings.recent_songs(), vec![pinned.clone()]);
        assert_eq!(settings.pinned_recent_files, vec![pinned]);
        assert!(settings.recent_files.is_empty());
    }

    #[test]
    fn pinned_recent_files_do_not_count_towards_the_limit_and_are_capped_at_twenty() {
        let mut settings = Settings::default();
        for index in 0..MAX_PINNED_RECENT_FILES.saturating_add(3) {
            let path = PathBuf::from(format!("/songs/pinned{index}.gp"));
            settings.add_recent(path.clone());
            settings.set_recent_pinned(&path, true);
        }
        assert_eq!(settings.pinned_recent_files.len(), MAX_PINNED_RECENT_FILES);
        for index in 0..MAX_RECENT_FILES.saturating_add(4) {
            settings.add_recent(PathBuf::from(format!("/songs/recent{index}.gp")));
        }
        assert_eq!(settings.recent_files.len(), MAX_RECENT_FILES);
        assert_eq!(
            settings.recent_songs().len(),
            MAX_PINNED_RECENT_FILES + MAX_RECENT_FILES
        );
        settings.sanitize();
        assert_eq!(settings.pinned_recent_files.len(), MAX_PINNED_RECENT_FILES);
        assert_eq!(settings.recent_files.len(), MAX_RECENT_FILES);
    }

    #[test]
    fn blink_on_the_beat_is_on_by_default_and_saved() {
        assert!(Settings::default().blink_on_beat);
        // A settings file from before the switch has it on.
        let old: Settings = serde_json::from_str("{}").expect("older settings");
        assert!(old.blink_on_beat);
        let off = Settings {
            blink_on_beat: false,
            ..Settings::default()
        };
        let text = serde_json::to_string(&off).expect("serialize");
        let back: Settings = serde_json::from_str(&text).expect("deserialize");
        assert!(!back.blink_on_beat);
    }

    #[test]
    fn the_song_loudness_setting_is_off_by_default_and_round_trips() {
        // A settings file from before the setting, or from when it was on by default
        // (stored as `auto_loudness`), leaves it off.
        let old: Settings = serde_json::from_str(r#"{"plugins":true}"#).expect("deserialize");
        assert!(!old.auto_loudness);
        let was_on: Settings =
            serde_json::from_str(r#"{"auto_loudness":true}"#).expect("deserialize");
        assert!(!was_on.auto_loudness);
        let on = Settings {
            auto_loudness: true,
            ..Settings::default()
        };
        let text = serde_json::to_string(&on).expect("serialize");
        let back: Settings = serde_json::from_str(&text).expect("deserialize");
        assert!(back.auto_loudness);
    }

    #[test]
    fn plugin_folders_round_trip_and_are_cleaned() {
        // A settings file from the CLAP-only days has no folder list.
        let old: Settings = serde_json::from_str(r#"{"plugins":true}"#).expect("deserialize");
        assert!(old.plugins);
        assert!(old.plugin_folders.is_empty());
        let mut settings = Settings {
            plugins: true,
            plugin_folders: vec![
                PathBuf::from("/plugins/one"),
                PathBuf::from(""),
                PathBuf::from("/plugins/one"),
                PathBuf::from("/plugins/two"),
            ],
            ..Settings::default()
        };
        settings.sanitize();
        assert_eq!(
            settings.plugin_folders,
            vec![PathBuf::from("/plugins/one"), PathBuf::from("/plugins/two")]
        );
        let text = serde_json::to_string(&settings).expect("serialize");
        assert!(text.contains("plugin_folders"), "{text}");
        let back: Settings = serde_json::from_str(&text).expect("read back");
        assert_eq!(back, settings);
        // A hostile list cannot make every scan enormous.
        settings.plugin_folders = (0..MAX_PLUGIN_FOLDERS + 3)
            .map(|index| PathBuf::from(format!("/plugins/{index}")))
            .collect();
        settings.sanitize();
        assert_eq!(settings.plugin_folders.len(), MAX_PLUGIN_FOLDERS);
    }

    #[test]
    fn blocked_libraries_round_trip_and_are_cleaned() {
        // A settings file from before the blocklist has none.
        let old: Settings = serde_json::from_str(r#"{"plugins":true}"#).expect("deserialize");
        assert!(old.blocked_plugin_libraries.is_empty());
        let mut settings = Settings {
            blocked_plugin_libraries: vec![
                PathBuf::from("/plugins/crashy.clap"),
                PathBuf::from(""),
                PathBuf::from("/plugins/crashy.clap"),
                PathBuf::from("/plugins/crashy.vst3"),
            ],
            ..Settings::default()
        };
        settings.sanitize();
        assert_eq!(
            settings.blocked_plugin_libraries,
            vec![
                PathBuf::from("/plugins/crashy.clap"),
                PathBuf::from("/plugins/crashy.vst3")
            ]
        );
        let text = serde_json::to_string(&settings).expect("serialize");
        assert!(text.contains("blocked_plugin_libraries"), "{text}");
        let back: Settings = serde_json::from_str(&text).expect("read back");
        assert_eq!(back, settings);
        settings.blocked_plugin_libraries = (0..MAX_BLOCKED_PLUGINS + 3)
            .map(|index| PathBuf::from(format!("/plugins/{index}.clap")))
            .collect();
        settings.sanitize();
        assert_eq!(settings.blocked_plugin_libraries.len(), MAX_BLOCKED_PLUGINS);
    }

    #[test]
    fn a_saved_tone_from_before_the_newer_string_knobs_gets_its_kinds_values() {
        use gscore_play::StringKind;
        let mut settings: Settings = serde_json::from_value(serde_json::json!({
            "string_presets": [
                { "name": "Old Lead", "kind": "electric", "sound": { "level": 0.3 } },
                {
                    "name": "Own Corner",
                    "kind": "electric",
                    "sound": { "level": 0.3, "treble_corner": 800.0 },
                },
            ],
        }))
        .expect("the settings");
        let old = settings.string_presets[0].sound;
        assert_eq!(old.treble_corner, None);
        settings.sanitize();
        let electric = gscore_audio::default_string_model(StringKind::Electric);
        let filled = settings.string_presets[0].sound;
        assert_eq!(
            filled,
            old.for_kind(StringKind::Electric),
            "it plays the same"
        );
        assert_eq!(filled.treble_corner, Some(electric.treble_corner));
        assert_eq!(filled.inharmonicity, Some(electric.inharmonicity));
        assert_eq!(filled.fretted_sustain, Some(electric.fretted_sustain));
        assert_ne!(filled.pickup, PickupSetting::Unset);
        // A knob the tone was saved with stays its own; the file holds the values now.
        assert_eq!(settings.string_presets[1].sound.treble_corner, Some(800.0));
        let text = serde_json::to_string(&settings).expect("the settings as JSON");
        let back: Settings = serde_json::from_str(&text).expect("read back");
        assert_eq!(back.string_presets[0].sound, filled);
    }

    #[test]
    fn a_sample_rate_not_offered_becomes_automatic() {
        let mut settings = Settings {
            sample_rate: Some(1),
            ..Settings::default()
        };
        settings.sanitize();
        assert_eq!(settings.sample_rate, None);
        settings.sample_rate = Some(48_000);
        settings.sanitize();
        assert_eq!(settings.sample_rate, Some(48_000));
    }

    #[test]
    fn view_state_round_trips_through_the_settings() {
        let mut view = ViewState::default();
        view.theme = ThemeChoice::Dark;
        view.set_zoom(1.5);
        view.show_track_grid = false;
        view.show_sync_strip = true;
        let mut settings = Settings::from_view(&view);
        let mut restored = ViewState::default();
        settings.apply_to_view(&mut restored);
        assert_eq!(restored, view);
        settings.zoom = f32::NAN;
        settings.grid_height_chosen = Some(f32::INFINITY);
        settings.autosave_seconds = u64::MAX;
        settings.sanitize();
        assert_eq!(settings.zoom, 1.0);
        assert_eq!(settings.grid_height_chosen, None);
        assert_eq!(settings.autosave_seconds, DEFAULT_AUTOSAVE_SECONDS);
    }

    #[test]
    fn the_sync_strip_is_hidden_at_first_and_its_state_is_kept() {
        assert!(!Settings::default().show_sync_strip);
        let settings = Settings {
            show_sync_strip: true,
            sync_strip_height_chosen: Some(144.0),
            ..Settings::default()
        };
        let text = serde_json::to_string(&settings).expect("serialize");
        let back: Settings = serde_json::from_str(&text).expect("read back");
        assert!(back.show_sync_strip);
        assert_eq!(back.sync_strip_height_chosen, Some(144.0));
    }

    #[test]
    fn only_changed_shortcuts_are_stored_and_bad_ones_are_skipped() {
        let mut settings = Settings::default();
        settings.store_shortcuts(&Keymap::default());
        assert!(settings.shortcuts.is_empty(), "nothing changed");

        let mut keymap = Keymap::default();
        let chord = gscore_edit::Chord::parse("Cmd+Alt+K").expect("a valid chord");
        keymap
            .bind(gscore_edit::ActionId::Copy, chord)
            .expect("copy can be bound");
        settings.store_shortcuts(&keymap);
        assert_eq!(
            settings.shortcuts.get("copy"),
            Some(&["Cmd+Alt+K".to_owned()][..])
        );
        assert_eq!(settings.shortcuts.len(), 1);
        let mut loaded = Keymap::default();
        settings
            .apply_shortcuts(&mut loaded)
            .expect("valid shortcuts");
        assert_eq!(loaded, keymap);

        // A broken entry is reported; the usable ones still apply.
        settings
            .shortcuts
            .insert("no_such_action".to_owned(), vec!["Cmd+J".to_owned()]);
        let mut loaded = Keymap::default();
        assert!(settings.apply_shortcuts(&mut loaded).is_err());
        assert_eq!(loaded.keys_for(gscore_edit::ActionId::Copy), [chord]);
    }

    #[test]
    fn the_autosave_interval_sets_the_snapshot_interval() {
        let mut settings = Settings::default();
        assert_eq!(
            settings.recovery_options().snapshot_interval,
            Duration::from_secs(DEFAULT_AUTOSAVE_SECONDS)
        );
        settings.autosave_seconds = 0;
        assert!(settings.recovery_options().snapshot_interval.is_zero());
    }

    fn viewport(
        inner: Option<(f32, f32)>,
        outer_at: Option<(f32, f32)>,
        maximized: bool,
        fullscreen: bool,
    ) -> egui::ViewportInfo {
        let size = inner.unwrap_or((0.0, 0.0));
        egui::ViewportInfo {
            inner_rect: inner
                .map(|(w, h)| egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
            outer_rect: outer_at.map(|(x, y)| {
                egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(size.0, size.1))
            }),
            maximized: Some(maximized),
            fullscreen: Some(fullscreen),
            ..egui::ViewportInfo::default()
        }
    }

    #[test]
    fn the_window_mode_is_remembered_without_a_position() {
        // Wayland: a size but no position. The window is still remembered.
        let normal =
            WindowState::of_viewport(&viewport(Some((900.0, 700.0)), None, false, false), None)
                .expect("remembered");
        assert_eq!(normal.position(), None);
        assert_eq!(normal.size(), [900.0, 700.0]);
        // Maximized, then fullscreen: the normal size stays for when the mode is left.
        let maximized = WindowState::of_viewport(
            &viewport(Some((1920.0, 1080.0)), None, true, false),
            Some(normal),
        )
        .expect("remembered");
        assert!(maximized.maximized);
        assert_eq!(maximized.size(), [900.0, 700.0]);
        let fullscreen = WindowState::of_viewport(
            &viewport(Some((1920.0, 1080.0)), None, false, true),
            Some(maximized),
        )
        .expect("remembered");
        assert!(fullscreen.fullscreen && !fullscreen.maximized);
        assert_eq!(fullscreen.size(), [900.0, 700.0]);
        // Where the system tells the position (X11, Windows), it is kept.
        let placed = WindowState::of_viewport(
            &viewport(Some((800.0, 600.0)), Some((40.0, 30.0)), false, false),
            Some(fullscreen),
        )
        .expect("remembered");
        assert_eq!(placed.position(), Some([40.0, 30.0]));
        assert!(!placed.fullscreen);
        // No size yet: nothing to remember.
        assert_eq!(
            WindowState::of_viewport(&viewport(None, None, false, false), None),
            None
        );
    }

    #[test]
    fn window_settings_from_before_fullscreen_still_load() {
        let old = r#"{"window":{"x":10.0,"y":20.0,"width":900.0,"height":700.0,"maximized":true}}"#;
        let settings: Settings = serde_json::from_str(old).expect("deserialize");
        let window = settings.window.expect("window");
        assert_eq!(window.position(), Some([10.0, 20.0]));
        assert!(window.maximized && !window.fullscreen);
    }

    #[test]
    fn empty_staves_are_hidden_even_where_an_older_file_kept_them() {
        // The old key held the old default for everyone; it is not read.
        let old = r#"{"hide_empty_staves":false}"#;
        let settings: Settings = serde_json::from_str(old).expect("deserialize");
        assert!(settings.hide_empty_staves);
        let chosen = r#"{"empty_staves_hidden":false}"#;
        let settings: Settings = serde_json::from_str(chosen).expect("deserialize");
        assert!(!settings.hide_empty_staves, "a choice made since is kept");
    }

    #[test]
    fn file_positions_keep_the_newest_place_of_each_file() {
        let mut settings = Settings::default();
        let position = |path: &str, measure: usize| FilePosition {
            path: PathBuf::from(path),
            measure,
            ..FilePosition::default()
        };
        settings.remember_position(position("a.gp", 1));
        settings.remember_position(position("b.gp", 2));
        // Opening a file again replaces its place and makes it the newest.
        settings.remember_position(position("a.gp", 3));
        assert_eq!(settings.file_positions.len(), 2);
        assert_eq!(settings.file_positions[0].measure, 3);
        assert_eq!(
            settings
                .position_for(Path::new("a.gp"))
                .map(|position| position.measure),
            Some(3)
        );
        assert!(settings.position_for(Path::new("missing.gp")).is_none());
        // A hostile or broken settings file cannot make the list grow without bound.
        for index in 0..MAX_FILE_POSITIONS + 5 {
            settings.remember_position(position(&format!("{index}.gp"), index));
        }
        settings.sanitize();
        assert_eq!(settings.file_positions.len(), MAX_FILE_POSITIONS);
    }

    #[test]
    fn a_json_round_trip_keeps_every_field() {
        let mut settings = Settings::default();
        settings.add_recent(PathBuf::from("/tabs/song.gp"));
        settings
            .shortcuts
            .insert("copy".to_owned(), vec!["Cmd+K".to_owned()]);
        settings.grid_height_chosen = Some(180.0);
        settings.open_files = vec![PathBuf::from("/tabs/a.gp"), PathBuf::from("/tabs/b.gp")];
        settings.active_file = Some(PathBuf::from("/tabs/b.gp"));
        settings.hidden_plugins = vec!["/plugins/one.clap#com.example.reverb".to_owned()];
        settings.blocked_plugin_libraries = vec![PathBuf::from("/plugins/crashy.clap")];
        settings.last_dialog_dir = Some(PathBuf::from("/tabs"));
        settings.file_positions = vec![FilePosition {
            path: PathBuf::from("/tabs/b.gp"),
            track: 1,
            staff: 0,
            measure: 4,
            voice: 0,
            beat: 2,
            string: 5,
            shown_track: 1,
            score: FileScore::View {
                name: "Guitars".to_owned(),
            },
            selection: Some(FileSelection::Beats {
                track: 1,
                staff: 0,
                voice: 0,
                anchor_measure: 2,
                anchor_beat: 0,
                focus_measure: 4,
                focus_beat: 2,
            }),
        }];
        settings.window = Some(WindowState {
            x: Some(10.0),
            y: Some(20.0),
            width: 900.0,
            height: 700.0,
            maximized: false,
            fullscreen: true,
        });
        let text = serde_json::to_string(&settings).expect("serialize");
        let back: Settings = serde_json::from_str(&text).expect("deserialize");
        assert_eq!(back, settings);
    }
}
