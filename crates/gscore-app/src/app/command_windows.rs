//! What the menus and tiles open, for the command palette: windows, dialogs, exports and
//! the switches of the View menu. Those with an action in the keymap are found as actions.

use gscore_edit::ActionId;

use super::GuitarScoreApp;
use super::command_search::Sign;
use super::edit_palette::PaletteSnapshot;
use super::edit_staff::Dialog;
use super::icons::Icon;
use super::note_tools::NoteTool;
use super::tiles::Face;
use crate::export::ExportFormat;

/// Something the palette opens or switches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Window {
    Tuner,
    Transpose,
    PalmMutes,
    Tool(NoteTool),
    Updates,
    Logs,
    About,
    Shortcuts,
    Plugins,
    SongInfo,
    PageLayout,
    EditorSettings,
    MetronomeSettings,
    AudioSettings,
    InputSettings,
    SoundChain,
    MasterChain,
    ReverbBus,
    CompressorBus,
    ChorusBus,
    Tuning,
    KitRoom,
    ScoreViews,
    Harmonic,
    Staff(Dialog),
    ImportMidi,
    ImportTuxGuitar,
    OpenLink,
    ShareLink,
    Export(ExportFormat),
    Stems,
    Compare,
    LinkAudio,
    LinkVideo,
    TrackGrid,
    TrackPanel,
    EditPanel,
    SyncStrip,
    PanelSizes,
}

/// The windows that are always the same few.
const WINDOWS: &[Window] = &[
    Window::Tuner,
    Window::Transpose,
    Window::PalmMutes,
    Window::Updates,
    Window::Logs,
    Window::About,
    Window::Shortcuts,
    Window::Plugins,
    Window::SongInfo,
    Window::PageLayout,
    Window::EditorSettings,
    Window::MetronomeSettings,
    Window::AudioSettings,
    Window::InputSettings,
    Window::SoundChain,
    Window::MasterChain,
    Window::ReverbBus,
    Window::CompressorBus,
    Window::ChorusBus,
    Window::Tuning,
    Window::KitRoom,
    Window::ScoreViews,
    Window::Harmonic,
    Window::Staff(Dialog::Tempo),
    Window::Staff(Dialog::Clef),
    Window::Staff(Dialog::RepeatStart),
    Window::Staff(Dialog::RepeatEnd),
    Window::Staff(Dialog::Endings),
    Window::Staff(Dialog::Feel),
    Window::Staff(Dialog::Directions),
    Window::Staff(Dialog::Break),
    Window::Staff(Dialog::Bars),
    Window::ImportMidi,
    Window::ImportTuxGuitar,
    Window::OpenLink,
    Window::ShareLink,
    Window::Stems,
    Window::Compare,
    Window::LinkAudio,
    Window::LinkVideo,
    Window::TrackGrid,
    Window::TrackPanel,
    Window::EditPanel,
    Window::SyncStrip,
    Window::PanelSizes,
];

impl Window {
    /// Every window, tool and export.
    pub(super) fn all() -> impl Iterator<Item = Window> {
        WINDOWS
            .iter()
            .copied()
            .chain(NoteTool::ALL.into_iter().map(Window::Tool))
            .chain(ExportFormat::ALL.into_iter().map(Window::Export))
    }

    /// The row's words, and other words that find it.
    pub(super) fn names(self) -> (String, &'static str) {
        let (label, words) = match self {
            Window::Tuner => ("Tuner…", "tune pitch reference tone"),
            Window::Transpose => ("Transpose…", "transposition key semitones"),
            Window::PalmMutes => ("Palm mutes…", "pm many notes"),
            Window::Tool(tool) => return (tool.title().to_owned(), "note tool piano drums"),
            Window::Updates => ("Check for updates…", "upgrade new version release"),
            Window::Logs => ("Show app logs…", "errors debug"),
            Window::About => ("About GuitarScore", "version license"),
            Window::Shortcuts => ("Keyboard shortcuts…", "keymap keys bindings"),
            Window::Plugins => ("Plugins…", "vst clap lv2"),
            Window::SongInfo => ("Song information…", "title artist album notes settings"),
            Window::PageLayout => ("Page layout…", "paper margins header footer settings"),
            Window::EditorSettings => ("Editor settings…", "theme startup auto save preferences"),
            Window::MetronomeSettings => ("Metronome settings…", "click count-in"),
            Window::AudioSettings => ("Audio settings…", "output soundfont midi device"),
            Window::InputSettings => ("Input settings…", "microphone guitar interface"),
            Window::SoundChain => ("Sound chain…", "tone amp effects pedals preset"),
            Window::MasterChain => ("Master sound chain…", "effects mastering"),
            Window::ReverbBus => ("Reverb bus…", "mixer room"),
            Window::CompressorBus => ("Compressor bus…", "mixer"),
            Window::ChorusBus => ("Chorus bus…", "mixer"),
            Window::Tuning => ("Tuning and capo…", "strings drop d"),
            Window::KitRoom => ("Drum kit room…", "microphones"),
            Window::ScoreViews => ("Score views…", "parts tracks shown"),
            Window::Harmonic => ("Harmonic…", "natural artificial pinch tapped"),
            Window::Staff(dialog) => match dialog {
                Dialog::Tempo => ("Tempo…", "bpm speed tap"),
                Dialog::Time => ("Time signature…", ""),
                Dialog::Key => ("Key signature…", ""),
                Dialog::Clef => ("Clef…", "treble bass alto tenor"),
                Dialog::Section => ("Section…", ""),
                Dialog::RepeatStart => ("Repeat start…", "repeat open sign"),
                Dialog::RepeatEnd => ("Repeat end…", "repeat close sign times"),
                Dialog::Endings => ("Alternative endings…", "volta first second"),
                Dialog::Feel => ("Swing feel…", "triplet shuffle"),
                Dialog::Fermata => ("Fermata…", ""),
                Dialog::Directions => ("Jumps and codas…", "segno da capo dal segno fine"),
                Dialog::Break => ("Line or page break…", "system"),
                Dialog::Bars => ("Bars per line…", "system layout"),
            },
            Window::ImportMidi => ("Import MIDI…", "mid open"),
            Window::ImportTuxGuitar => ("Import TuxGuitar…", "tg open"),
            Window::OpenLink => ("Open a share link…", "import url"),
            Window::ShareLink => ("Share link…", "export url send"),
            Window::Export(format) => {
                return (format!("Export {}…", format.label()), "save as render file");
            }
            Window::Stems => ("Export stems (WAV)…", "tracks audio"),
            Window::Compare => ("Compare with…", "diff merge differences"),
            Window::LinkAudio => ("Link audio…", "recording sync backing track"),
            Window::LinkVideo => ("Link YouTube video…", "sync"),
            Window::TrackGrid => ("Track grid", "show hide view panel"),
            Window::TrackPanel => ("Track panel", "show hide view"),
            Window::EditPanel => ("Edit palette", "show hide view panel"),
            Window::SyncStrip => ("Sync strip", "show hide view recording"),
            Window::PanelSizes => ("Reset panel sizes", "view layout"),
        };
        (label.to_owned(), words)
    }

    pub(super) fn sign(self) -> Sign {
        let icon = match self {
            Window::Tuner => Icon::Tuner,
            Window::Transpose | Window::Tuning => Icon::TuningFork,
            Window::PalmMutes => return Sign::Face(Face::Text("P.M.")),
            Window::Tool(NoteTool::Fretboard) => Icon::Fretboard,
            Window::Tool(NoteTool::Keyboard) => Icon::PianoKeys,
            Window::Tool(NoteTool::Drums) | Window::KitRoom => Icon::DrumMap,
            Window::Updates => Icon::Revert,
            Window::Logs => Icon::Sections,
            Window::About => Icon::FullInterface,
            Window::Shortcuts
            | Window::EditorSettings
            | Window::AudioSettings
            | Window::InputSettings => Icon::Settings,
            Window::MetronomeSettings => Icon::Metronome,
            Window::SongInfo => Icon::Rename,
            Window::PageLayout => Icon::Print,
            Window::Plugins | Window::SoundChain | Window::MasterChain => Icon::StompBox,
            Window::ReverbBus | Window::CompressorBus | Window::ChorusBus => Icon::Mixer,
            Window::ScoreViews => Icon::Eye,
            Window::Harmonic => return Sign::Face(Face::Text("Harm.")),
            Window::Staff(dialog) => {
                return Sign::Face(match dialog {
                    Dialog::Tempo => Face::Tempo,
                    Dialog::Time => Face::TimeSig,
                    Dialog::Key => Face::KeySig,
                    Dialog::Clef => super::edit_staff::CLEF_FACE,
                    Dialog::Section => Face::Section,
                    Dialog::RepeatStart => Face::RepeatStart,
                    Dialog::RepeatEnd => Face::RepeatEnd,
                    Dialog::Endings => Face::Endings,
                    Dialog::Feel => Face::Swing,
                    Dialog::Fermata => Face::Fermata,
                    Dialog::Directions => super::edit_staff::DIRECTIONS_FACE,
                    Dialog::Break => Face::Break,
                    Dialog::Bars => Face::Bars,
                });
            }
            Window::ImportMidi | Window::ImportTuxGuitar | Window::OpenLink => Icon::Import,
            Window::ShareLink | Window::Stems | Window::Export(_) => Icon::Export,
            Window::Compare => Icon::Swap,
            Window::LinkAudio | Window::SyncStrip => Icon::Waveform,
            Window::LinkVideo => Icon::Video,
            Window::TrackGrid => Icon::PanelBottom,
            Window::TrackPanel => Icon::PanelRight,
            Window::EditPanel | Window::PanelSizes => Icon::PanelLeft,
        };
        Sign::Icon(icon)
    }

    /// The group it is in.
    pub(super) fn group(self) -> &'static str {
        match self {
            Window::Harmonic | Window::PalmMutes => "Note",
            Window::Staff(_) => "Bar",
            Window::SoundChain | Window::Tuning | Window::KitRoom => "Track",
            Window::TrackGrid
            | Window::TrackPanel
            | Window::EditPanel
            | Window::SyncStrip
            | Window::PanelSizes
            | Window::ScoreViews => "View",
            Window::ImportMidi
            | Window::ImportTuxGuitar
            | Window::OpenLink
            | Window::ShareLink
            | Window::Export(_)
            | Window::Stems
            | Window::Compare
            | Window::LinkAudio
            | Window::LinkVideo
            | Window::SongInfo
            | Window::PageLayout => "File",
            _ => "Tool",
        }
    }
}

/// Why a note effect cannot be set.
pub(super) const NEEDS_NOTE: &str = "Needs a note";

impl GuitarScoreApp {
    /// Whether this version of the app has `window` at all.
    pub(super) fn has_window(&self, window: Window) -> bool {
        let desktop = cfg!(not(target_arch = "wasm32"));
        match window {
            Window::Plugins | Window::Compare => desktop,
            Window::Export(format) => format.available(),
            Window::Stems => ExportFormat::Audio(gscore_audio::AudioFileFormat::Wav).available(),
            Window::LinkVideo => self.video.available(),
            _ => true,
        }
    }

    /// Why `window` cannot be opened now, if it cannot; `snapshot` is `None` without a song
    /// to edit.
    pub(super) fn window_off(
        &self,
        window: Window,
        snapshot: Option<&PaletteSnapshot>,
    ) -> Option<&'static str> {
        match window {
            Window::Updates => self.checking_for_updates().then_some("Checking already"),
            Window::Tuner
            | Window::Logs
            | Window::About
            | Window::Shortcuts
            | Window::Plugins
            | Window::EditorSettings
            | Window::MetronomeSettings
            | Window::AudioSettings
            | Window::InputSettings
            | Window::Tool(_)
            | Window::ImportMidi
            | Window::ImportTuxGuitar
            | Window::OpenLink
            | Window::TrackGrid
            | Window::TrackPanel
            | Window::EditPanel
            | Window::PanelSizes => None,
            _ => {
                let Some(snapshot) = snapshot else {
                    return Some(self.no_song());
                };
                match window {
                    Window::Harmonic if snapshot.note_targets.is_empty() => Some(NEEDS_NOTE),
                    Window::Tuning if self.on_drums() => Some("Not for drums"),
                    Window::KitRoom if !self.on_drums() => Some("Only for drums"),
                    Window::LinkVideo if !self.links_recording() => Some("Not for this song"),
                    _ => None,
                }
            }
        }
    }

    /// Why nothing can be edited: there is no song, or two are compared.
    pub(super) fn no_song(&self) -> &'static str {
        if self.tabs.get(self.active).is_some() {
            "Not in a comparison"
        } else {
            "Open a song first"
        }
    }

    /// Whether the shown track is a drum kit.
    fn on_drums(&self) -> bool {
        self.tabs.get(self.active).is_some_and(|tab| {
            tab.document
                .song()
                .track(gscore_model::TrackIndex::new(tab.track))
                .is_some_and(|track| track.is_percussion())
        })
    }

    /// Whether a switch is on; `None` for a window.
    pub(super) fn window_is_on(&self, window: Window) -> Option<bool> {
        match window {
            Window::TrackGrid => Some(self.view.show_track_grid),
            Window::TrackPanel => Some(self.view.show_track_panel),
            Window::EditPanel => Some(self.view.show_edit_panel),
            Window::SyncStrip => Some(self.view.show_sync_strip),
            Window::Tool(tool) => Some(self.note_tools.is_open(tool)),
            _ => None,
        }
    }

    /// Opens `window` (or switches it), as its menu entry or tile does.
    pub(super) fn open_window(
        &mut self,
        window: Window,
        snapshot: Option<&PaletteSnapshot>,
        ctx: &egui::Context,
    ) {
        use super::settings_window::SettingsTab;
        let track = self.tabs.get(self.active).map_or(0, |tab| tab.track);
        let settings = |app: &mut Self, page: SettingsTab| {
            app.open_settings_window();
            if let Some(window) = &mut app.settings_window {
                window.tab = page;
            }
        };
        match window {
            Window::Tuner => self.open_tuner(),
            Window::Transpose => self.open_transpose(),
            Window::PalmMutes => self.open_palm_mutes(),
            Window::Tool(tool) => self.toggle_note_tool(tool),
            Window::Updates => self.check_for_updates(ctx),
            Window::Logs => self.open_logs(),
            Window::About => self.open_about(),
            Window::Shortcuts => self.open_shortcut_editor(),
            Window::Plugins => self.open_plugin_list(),
            Window::SongInfo => settings(self, SettingsTab::Song),
            Window::PageLayout => self.open_page_settings(),
            Window::EditorSettings => settings(self, SettingsTab::Editor),
            Window::MetronomeSettings => settings(self, SettingsTab::Metronome),
            Window::AudioSettings => settings(self, SettingsTab::Audio),
            Window::InputSettings => self.open_input_settings(),
            Window::SoundChain => self.open_sound_chain(track),
            Window::MasterChain => self.open_master_chain_window(),
            Window::ReverbBus => self.open_reverb_bus_window(),
            Window::CompressorBus => self.open_compressor_bus_window(),
            Window::ChorusBus => self.open_chorus_bus_window(),
            Window::Tuning => self.open_tuning_dialog(track),
            Window::KitRoom => self.open_kit_room(track),
            Window::ScoreViews => self.open_score_views(),
            Window::Harmonic => {
                if let (Some(tab), Some(snapshot)) = (self.tabs.get_mut(self.active), snapshot) {
                    tab.edit_palette.effects.open_harmonic(snapshot);
                }
            }
            Window::Staff(dialog) => {
                if let (Some(tab), Some(snapshot)) = (self.tabs.get_mut(self.active), snapshot) {
                    tab.edit_palette.staff.open_dialog(dialog, snapshot);
                }
            }
            Window::ImportMidi => self.ask_import_midi(ctx),
            Window::ImportTuxGuitar => self.ask_import_tuxguitar(ctx),
            Window::OpenLink => self.ask_open_share_link(),
            Window::ShareLink => self.share_link_active(ctx),
            Window::Export(format) => self.ask_export(format, ctx),
            Window::Stems => self.ask_export_stems(ctx),
            #[cfg(not(target_arch = "wasm32"))]
            Window::Compare => self.pick_song_to_compare(ctx),
            #[cfg(target_arch = "wasm32")]
            Window::Compare => {}
            Window::LinkAudio => self.link_recording(ctx),
            Window::LinkVideo => self.ask_for_video(),
            Window::TrackGrid => self.view.show_track_grid = !self.view.show_track_grid,
            Window::TrackPanel => self.view.show_track_panel = !self.view.show_track_panel,
            Window::EditPanel => self.view.show_edit_panel = !self.view.show_edit_panel,
            Window::SyncStrip => {
                self.view.show_sync_strip = !self.view.show_sync_strip;
                self.save_settings();
            }
            Window::PanelSizes => self.reset_panel_sizes(),
        }
        ctx.request_repaint();
    }
}

/// The window that does more than a command with a value can.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Editor {
    Action(ActionId),
    Window(Window),
}

/// The windows beside the command `name` (a short name, an effect or a command id), with
/// what their rows say.
pub(super) fn editors(name: &str) -> &'static [(&'static str, Editor)] {
    use Editor::{Action, Window as Open};
    match name {
        "bend" | "set_held_bend" => {
            &[("Draw the bend in its editor…", Action(ActionId::ToggleBend))]
        }
        "whammy" => &[(
            "Draw the whammy bar in its editor…",
            Action(ActionId::ToggleWhammy),
        )],
        "trill" => &[("Open the trill window…", Action(ActionId::TrillOther))],
        "tremolo_picking" => &[("Open the tremolo window…", Action(ActionId::TremoloOther))],
        "grace" => &[("Open the grace note window…", Action(ActionId::GraceNote))],
        "harmonic" => &[("Open the harmonic window…", Open(Window::Harmonic))],
        "finger" => &[
            (
                "Open the left-hand window…",
                Action(ActionId::EditLeftFinger),
            ),
            (
                "Open the right-hand window…",
                Action(ActionId::EditRightFinger),
            ),
        ],
        "brush_stroke" => &[("Open the brush window…", Action(ActionId::ToggleBrushDown))],
        "arpeggio" => &[(
            "Open the arpeggio window…",
            Action(ActionId::ToggleArpeggioDown),
        )],
        "palm_mute" | "set_palm_mutes" => &[("Palm mute many notes…", Open(Window::PalmMutes))],
        "repeat" | "set_repeat" => &[
            (
                "Open the repeat window…",
                Open(Window::Staff(Dialog::RepeatEnd)),
            ),
            ("Alternative endings…", Open(Window::Staff(Dialog::Endings))),
        ],
        "tempo" | "set_measure_tempo" => &[(
            "Open the tempo window (tap a tempo)…",
            Open(Window::Staff(Dialog::Tempo)),
        )],
        "set_tempo" | "set_song_text" => &[("Open the song information…", Open(Window::SongInfo))],
        "time" | "set_time_signature" | "set_time_signature_here" => &[(
            "Open the time signature window…",
            Action(ActionId::TimeSignature),
        )],
        "key" | "set_key_signature" => &[(
            "Open the key signature window…",
            Action(ActionId::KeySignature),
        )],
        "section" | "set_section" | "clear_section" => {
            &[("Open the section window…", Action(ActionId::EditSection))]
        }
        "text" | "set_beat_text" => &[("Open the text window…", Action(ActionId::EditBeatText))],
        "set_clef" => &[("Open the clef window…", Open(Window::Staff(Dialog::Clef)))],
        "set_feel" => &[("Open the feel window…", Open(Window::Staff(Dialog::Feel)))],
        "set_fermata" => &[("Open the fermata window…", Action(ActionId::Fermata))],
        "set_directions" => &[(
            "Open the jumps window…",
            Open(Window::Staff(Dialog::Directions)),
        )],
        "set_system_break" | "set_score_line_break" => {
            &[("Open the break window…", Open(Window::Staff(Dialog::Break)))]
        }
        "set_bars_per_system" => &[(
            "Open the bars per line window…",
            Open(Window::Staff(Dialog::Bars)),
        )],
        "set_page_setup" => &[("Open the page layout…", Open(Window::PageLayout))],
        "set_lyric_line" => &[("Open the lyrics window…", Action(ActionId::EditLyrics))],
        "set_chord_diagram" => &[(
            "Open the chord diagram window…",
            Action(ActionId::EditChordDiagram),
        )],
        "tuplet" | "set_duration" => &[("Open the tuplet window…", Action(ActionId::TupletOther))],
        "transpose_song"
        | "transpose_track"
        | "transpose_notes"
        | "transpose_tunings"
        | "set_transposition"
        | "set_transpose_active" => &[("Open the transpose window…", Open(Window::Transpose))],
        "set_track_capo" | "set_track_strings" | "set_track_string_pitch" => {
            &[("Open the tuning window…", Open(Window::Tuning))]
        }
        "insert_track" => &[("Open the new track window…", Action(ActionId::AddTrack))],
        "set_score_view" | "delete_score_view" => {
            &[("Open the score views…", Open(Window::ScoreViews))]
        }
        "set_sound_switch"
        | "remove_sound_switch"
        | "add_track_sound"
        | "rename_track_sound"
        | "delete_track_sound"
        | "move_track_sound" => &[(
            "Open the sound automation…",
            Action(ActionId::SoundAutomation),
        )],
        "set_track_sound" | "set_track_program" | "set_track_sound_program" => {
            &[("Open the sound chain…", Open(Window::SoundChain))]
        }
        "set_track_volume" | "set_track_pan" | "set_track_reverb" | "set_track_chorus"
        | "set_master_volume" | "set_master_pan" => {
            &[("Show or hide the mixer", Action(ActionId::ToggleMixer))]
        }
        _ => &[],
    }
}
