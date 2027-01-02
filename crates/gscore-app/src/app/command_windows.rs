//! What the menus and tiles open, for the command palette: windows, dialogs, exports and
//! the switches of the View menu. Those with an action in the keymap are found as actions.

use gscore_edit::{ActionId, Command};

use gscore_model::{BarNumbers, LyricPlace, TabRhythm};

use super::GuitarScoreApp;
use super::command_search::Sign;
use super::edit_palette::PaletteSnapshot;
use super::edit_staff::Dialog;
use super::grid::GridAction;
use super::grid::lane::{LaneKind, OpenLane};
use super::icons::Icon;
use super::note_tools::NoteTool;
use super::page_menu::section_start;
use super::tiles::Face;
use crate::export::ExportFormat;
use crate::state::{ScoreView, ThemeChoice};

/// Something the palette opens or switches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Window {
    Tuner,
    Transpose,
    PalmMutes,
    LetRing,
    Fingering,
    BarLengths,
    Tool(NoteTool),
    Updates,
    Logs,
    About,
    BatchConvert,
    Shortcuts,
    Plugins,
    SongInfo,
    PageLayout,
    EditorSettings,
    MetronomeSettings,
    AudioSettings,
    InputSettings,
    MidiSettings,
    SoundChain,
    MasterChain,
    RecordingChain,
    ReverbBus,
    CompressorBus,
    ChorusBus,
    Tuning,
    KitRoom,
    ScoreViews,
    /// The views and layouts at the cursor's section.
    SectionLayout,
    Harmonic,
    Staff(Dialog),
    ImportMidi,
    ImportMusicXml,
    ImportTuxGuitar,
    OpenLink,
    ShareLink,
    Export(ExportFormat),
    Stems,
    /// "Save as template…".
    SaveTemplate,
    Compare,
    LinkAudio,
    /// "Save the audio in the file".
    AudioInFile,
    LinkVideo,
    Video,
    UnlinkAudio,
    UnlinkVideo,
    ClearRecent,
    Theme(ThemeChoice),
    Pages(ScoreView),
    LargerInterface,
    SmallerInterface,
    NormalInterface,
    TrackGrid,
    TrackPanel,
    EditPanel,
    SyncStrip,
    PanelSizes,
    Metronome,
    CountIn,
    CountInFourFour,
    BlinkOnBeat,
    TransparentImages,
    Loop,
    ReturnOnStop,
    ChordList,
    Diagrams,
    BarNumbers(BarNumbers),
    LyricPlace(LyricPlace),
    /// Where the tab has the stems of the cursor's voice.
    TabStems(TabRhythm),
    Dynamics,
    SlideText,
    ConcertTone,
    StandardReading,
    HearVoice,
    SpeedTrainer,
    FixedTempo,
    Notifications,
    Mute,
    Solo,
    RenameTrack,
    TrackColors,
    PageBreak,
    MoveTrackUp,
    MoveTrackDown,
    Monitor,
    VolumeLane,
    PanLane,
    TempoLane,
    PointTable(LaneKind),
    HideLanes,
}

/// The windows that are always the same few.
const WINDOWS: &[Window] = &[
    Window::Tuner,
    Window::Transpose,
    Window::PalmMutes,
    Window::LetRing,
    Window::Fingering,
    Window::BarLengths,
    Window::Updates,
    Window::Logs,
    Window::About,
    Window::BatchConvert,
    Window::Shortcuts,
    Window::Plugins,
    Window::SongInfo,
    Window::PageLayout,
    Window::EditorSettings,
    Window::MetronomeSettings,
    Window::AudioSettings,
    Window::InputSettings,
    Window::MidiSettings,
    Window::SoundChain,
    Window::MasterChain,
    Window::RecordingChain,
    Window::ReverbBus,
    Window::CompressorBus,
    Window::ChorusBus,
    Window::Tuning,
    Window::KitRoom,
    Window::ScoreViews,
    Window::SectionLayout,
    Window::Harmonic,
    Window::Staff(Dialog::Tempo),
    Window::Staff(Dialog::Clef),
    Window::Staff(Dialog::RepeatStart),
    Window::Staff(Dialog::RepeatEnd),
    Window::Staff(Dialog::Endings),
    Window::Staff(Dialog::Feel),
    Window::Staff(Dialog::Directions),
    Window::PageBreak,
    Window::ImportMidi,
    Window::ImportMusicXml,
    Window::ImportTuxGuitar,
    Window::OpenLink,
    Window::ShareLink,
    Window::Stems,
    Window::SaveTemplate,
    Window::Compare,
    Window::LinkAudio,
    Window::AudioInFile,
    Window::LinkVideo,
    Window::Video,
    Window::UnlinkAudio,
    Window::UnlinkVideo,
    Window::ClearRecent,
    Window::Theme(ThemeChoice::Light),
    Window::Theme(ThemeChoice::Dark),
    Window::Theme(ThemeChoice::System),
    Window::LargerInterface,
    Window::SmallerInterface,
    Window::NormalInterface,
    Window::TrackGrid,
    Window::TrackPanel,
    Window::EditPanel,
    Window::SyncStrip,
    Window::PanelSizes,
    Window::Metronome,
    Window::CountIn,
    Window::CountInFourFour,
    Window::BlinkOnBeat,
    Window::TransparentImages,
    Window::Loop,
    Window::ReturnOnStop,
    Window::ChordList,
    Window::Diagrams,
    Window::BarNumbers(BarNumbers::All),
    Window::BarNumbers(BarNumbers::EachLine),
    Window::BarNumbers(BarNumbers::None),
    Window::LyricPlace(LyricPlace::Below),
    Window::LyricPlace(LyricPlace::Above),
    Window::LyricPlace(LyricPlace::Hidden),
    Window::TabStems(TabRhythm::Above),
    Window::TabStems(TabRhythm::Below),
    Window::TabStems(TabRhythm::Hidden),
    Window::Dynamics,
    Window::SlideText,
    Window::ConcertTone,
    Window::StandardReading,
    Window::HearVoice,
    Window::SpeedTrainer,
    Window::FixedTempo,
    Window::Notifications,
    Window::Mute,
    Window::Solo,
    Window::RenameTrack,
    Window::TrackColors,
    Window::MoveTrackUp,
    Window::MoveTrackDown,
    Window::Monitor,
    Window::VolumeLane,
    Window::PanLane,
    Window::TempoLane,
    Window::PointTable(LaneKind::Volume),
    Window::PointTable(LaneKind::Pan),
    Window::PointTable(LaneKind::Tempo),
    Window::HideLanes,
];

impl Window {
    /// Every window, tool and export.
    pub(super) fn all() -> impl Iterator<Item = Window> {
        WINDOWS
            .iter()
            .copied()
            .chain(NoteTool::ALL.into_iter().map(Window::Tool))
            .chain(ExportFormat::ALL.into_iter().map(Window::Export))
            .chain(ScoreView::ALL.into_iter().map(Window::Pages))
    }

    /// The row's words, and other words that find it.
    pub(super) fn names(self) -> (String, &'static str) {
        let (label, words) = match self {
            Window::Tuner => ("Tuner…", "tune pitch reference tone"),
            Window::Transpose => ("Transpose…", "transposition key semitones"),
            Window::PalmMutes => ("Palm mutes…", "pm many notes"),
            Window::LetRing => ("Let ring…", "sustain many notes strings"),
            Window::Fingering => ("Fingering…", "frets position strings neck region move"),
            Window::BarLengths => (
                "Fill bars with rests…",
                "check bar lengths duration complete reduce short long incomplete",
            ),
            Window::Tool(tool) => return (tool.title().to_owned(), "note tool piano drums"),
            Window::Updates => ("Check for updates…", "upgrade new version release"),
            Window::Logs => ("Show app logs…", "errors debug"),
            Window::About => ("About GuitarScore", "version license"),
            Window::BatchConvert => ("Convert files…", "batch converter folder files convert-all"),
            Window::Shortcuts => ("Keyboard shortcuts…", "keymap keys bindings"),
            Window::Plugins => ("Plugins…", "vst clap lv2"),
            Window::SongInfo => ("Song information…", "title artist album notes settings"),
            Window::PageLayout => ("Page layout…", "paper margins header footer settings"),
            Window::EditorSettings => ("Editor settings…", "theme startup auto save preferences"),
            Window::MetronomeSettings => ("Metronome settings…", "click count-in"),
            Window::AudioSettings => ("Audio settings…", "output soundfont device"),
            Window::InputSettings => ("Input settings…", "microphone guitar interface"),
            Window::MidiSettings => ("MIDI settings…", "keyboard amp pedalboard device port"),
            Window::SoundChain => ("Sound chain…", "tone amp effects pedals preset"),
            Window::MasterChain => ("Master sound chain…", "effects mastering"),
            Window::RecordingChain => (
                "Audio sound chain…",
                "recording effects eq equalizer backing track",
            ),
            Window::ReverbBus => ("Reverb bus…", "mixer room"),
            Window::CompressorBus => ("Compressor bus…", "mixer"),
            Window::ChorusBus => ("Chorus bus…", "mixer"),
            Window::Tuning => ("Tuning and capo…", "strings drop d"),
            Window::KitRoom => ("Drum kit room…", "microphones"),
            Window::ScoreViews => (
                "Views and layouts…",
                "score views parts tracks shown layout arranger bars per line break system \
                 sections grid lines arrange",
            ),
            Window::SectionLayout => (
                super::page_menu::SECTION_LAYOUT,
                "views layouts arranger bars per line lines",
            ),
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
            },
            Window::ImportMidi => ("Import MIDI…", "mid open"),
            Window::ImportMusicXml => ("Import MusicXML…", "xml mxl open musescore"),
            Window::ImportTuxGuitar => ("Import TuxGuitar…", "tg open"),
            Window::OpenLink => ("Open a share link…", "import url"),
            Window::ShareLink => ("Share link…", "export url send"),
            Window::Export(format) => {
                return (format!("Export {}…", format.label()), "save as render file");
            }
            Window::SaveTemplate => ("Save as template…", "new song tracks sounds"),
            Window::Stems => ("Export stems (WAV)…", "tracks audio daw handover mono"),
            Window::Compare => ("Compare with…", "diff merge differences"),
            Window::LinkAudio => ("Link audio…", "recording sync backing track"),
            Window::AudioInFile => (
                "Save the audio in the file",
                "embed recording backing track include copy",
            ),
            Window::LinkVideo => ("Link YouTube video…", "sync"),
            Window::Video => ("Video window", "show hide toggle youtube view"),
            Window::UnlinkAudio => ("Unlink audio…", "remove recording sync backing track"),
            Window::UnlinkVideo => ("Unlink YouTube video", "remove"),
            Window::ClearRecent => ("Clear recent files", "songs list"),
            Window::Theme(theme) => match theme {
                ThemeChoice::Light => ("Light score", "theme bright white paper"),
                ThemeChoice::Dark => ("Dark score", "theme night mode"),
                ThemeChoice::System => ("Score like the system", "theme dark light mode"),
            },
            Window::Pages(view) => return (view.label().to_owned(), "score view layout pages"),
            Window::LargerInterface => ("Larger interface", "zoom ui size bigger scale"),
            Window::SmallerInterface => ("Smaller interface", "zoom ui size scale"),
            Window::NormalInterface => ("Normal interface size", "zoom ui reset scale"),
            Window::TrackGrid => ("Track grid", "show hide view panel"),
            Window::TrackPanel => ("Track panel", "show hide view"),
            Window::EditPanel => ("Edit palette", "show hide view panel"),
            Window::SyncStrip => ("Sync strip", "show hide view recording"),
            Window::PanelSizes => ("Reset panel sizes", "view layout"),
            Window::Metronome => ("Metronome on or off", "click toggle"),
            Window::CountIn => ("Count-in", "toggle on off lead in"),
            Window::CountInFourFour => (
                "Count-in always in 4/4",
                "polyrhythm time signature lead in",
            ),
            Window::BlinkOnBeat => ("Blink on the beat", "metronome icon flash pulse visual"),
            Window::TransparentImages => {
                ("Transparent PNG images", "export background paper picture")
            }
            Window::Loop => ("Loop selection", "repeat practice toggle on off"),
            Window::ReturnOnStop => ("Return on Stop", "toggle cursor back start"),
            Window::ChordList => (
                "Chord diagrams at the top of the score",
                "list diagrams header show toggle",
            ),
            Window::Diagrams => (
                "Show chord diagrams with the chord names",
                "show hide toggle chord names grid",
            ),
            Window::BarNumbers(numbers) => match numbers {
                BarNumbers::All => ("Number every bar", "bar numbers measure show all"),
                BarNumbers::EachLine => (
                    "Number the first bar of each line",
                    "bar numbers measure show system",
                ),
                BarNumbers::None => ("No bar numbers", "hide measure numbers"),
            },
            Window::LyricPlace(place) => match place {
                LyricPlace::Below => ("Lyrics below the staff", "text words place show under"),
                LyricPlace::Above => ("Lyrics above the staff", "text words place show over"),
                LyricPlace::Hidden => ("Hide the lyrics", "text words place show no"),
            },
            Window::TabStems(place) => match place {
                TabRhythm::Above => (
                    "This voice's stems above the tablature",
                    "tab rhythm beams voice up over",
                ),
                TabRhythm::Below => (
                    "This voice's stems below the tablature",
                    "tab rhythm beams voice down under",
                ),
                TabRhythm::Hidden => (
                    "Hide this voice's tablature stems",
                    "tab rhythm beams voice no",
                ),
            },
            Window::Dynamics => (
                "Dynamics in the score",
                "show hide toggle mf forte piano loudness",
            ),
            Window::SlideText => ("“sl.” at slides", "show hide toggle legato slide text sl."),
            Window::ConcertTone => (
                "Concert tone",
                "concert pitch transposing instruments sounding written notes toggle",
            ),
            Window::StandardReading => (
                "Read other tunings as standard",
                "capo drop eb transposed notation written notes key toggle",
            ),
            Window::HearVoice => (
                "Hear only this voice",
                "solo mute voices listen playback toggle",
            ),
            Window::SpeedTrainer => ("Speed trainer", "toggle practice faster tempo on off"),
            Window::FixedTempo => ("Fixed tempo", "one tempo whole song bpm"),
            Window::Notifications => ("Notifications", "messages bell"),
            Window::Mute => ("Mute track", "silence unmute toggle"),
            Window::Solo => ("Solo track", "unsolo toggle alone"),
            Window::RenameTrack => (
                "Track properties…",
                "rename track name short name played by symbol color written pitch transposing instrument \
                 trumpet saxophone clarinet reads in",
            ),
            Window::TrackColors => ("Track colors…", "gradient rainbow all tracks color palette"),
            Window::PageBreak => ("Page break before this bar", "start new page toggle on off"),
            Window::MoveTrackUp => ("Move track up", "order reorder sort"),
            Window::MoveTrackDown => ("Move track down", "order reorder sort"),
            Window::Monitor => ("Hear input through track", "monitor guitar live toggle"),
            Window::VolumeLane => ("Volume automation", "show hide lane fader"),
            Window::PanLane => ("Pan automation", "show hide lane balance"),
            Window::TempoLane => ("Tempo automation", "show hide lane"),
            Window::PointTable(kind) => match kind {
                LaneKind::Volume => ("Volume points…", "automation table list edit type"),
                LaneKind::Pan => ("Pan points…", "automation table list edit type balance"),
                LaneKind::Tempo => ("Tempo points…", "automation table list edit type bpm"),
            },
            Window::HideLanes => ("Hide all automations", "lanes close"),
        };
        (label.to_owned(), words)
    }

    pub(super) fn sign(self) -> Sign {
        let icon = match self {
            Window::Tuner => Icon::Tuner,
            Window::Transpose | Window::Tuning => Icon::TuningFork,
            Window::PalmMutes => return Sign::Face(Face::Text("P.M.")),
            Window::LetRing => return Sign::Face(Face::Text("l.r.")),
            Window::Tool(NoteTool::Fretboard) | Window::Fingering => Icon::Fretboard,
            Window::Tool(NoteTool::Keyboard) => Icon::PianoKeys,
            Window::Tool(NoteTool::Drums) | Window::KitRoom => Icon::DrumMap,
            Window::Updates => Icon::Revert,
            Window::Logs => Icon::Sections,
            Window::About => Icon::FullInterface,
            Window::BatchConvert => Icon::Export,
            Window::Shortcuts
            | Window::EditorSettings
            | Window::AudioSettings
            | Window::InputSettings
            | Window::MidiSettings => Icon::Settings,
            Window::MetronomeSettings => Icon::Metronome,
            Window::SongInfo => Icon::Rename,
            Window::PageLayout => Icon::Print,
            Window::Plugins | Window::SoundChain | Window::MasterChain | Window::RecordingChain => {
                Icon::StompBox
            }
            Window::ReverbBus | Window::CompressorBus | Window::ChorusBus => Icon::Mixer,
            Window::ScoreViews | Window::SectionLayout => Icon::Eye,
            Window::Harmonic => return Sign::Face(Face::Text("Harm.")),
            Window::BarLengths => return Sign::Face(Face::TimeSig),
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
                });
            }
            Window::ImportMidi
            | Window::ImportMusicXml
            | Window::ImportTuxGuitar
            | Window::OpenLink => Icon::Import,
            Window::SaveTemplate => Icon::Save,
            Window::ShareLink | Window::Stems | Window::Export(_) | Window::TransparentImages => {
                Icon::Export
            }
            Window::Compare => Icon::Swap,
            Window::AudioInFile => Icon::AudioInFile,
            Window::LinkAudio | Window::SyncStrip => Icon::Waveform,
            Window::LinkVideo | Window::Video | Window::UnlinkVideo => Icon::Video,
            Window::UnlinkAudio => Icon::Waveform,
            Window::ClearRecent => Icon::Delete,
            Window::Theme(_) | Window::Pages(_) => Icon::Eye,
            Window::LargerInterface => Icon::ZoomIn,
            Window::SmallerInterface | Window::NormalInterface => Icon::ZoomOut,
            Window::TrackGrid => Icon::PanelBottom,
            Window::TrackPanel => Icon::PanelRight,
            Window::Metronome => Icon::Metronome,
            Window::CountIn | Window::CountInFourFour => Icon::CountIn,
            Window::BlinkOnBeat => Icon::Metronome,
            Window::Loop => Icon::Loop,
            Window::ReturnOnStop => Icon::ReturnOnStop,
            Window::ChordList
            | Window::Diagrams
            | Window::BarNumbers(_)
            | Window::LyricPlace(_)
            | Window::TabStems(_)
            | Window::Dynamics
            | Window::SlideText
            | Window::ConcertTone
            | Window::StandardReading => Icon::Print,
            Window::HearVoice => Icon::Solo,
            Window::SpeedTrainer => Icon::SpeedTrainer,
            Window::FixedTempo => Icon::SpeedTrainer,
            Window::Notifications => Icon::Bell,
            Window::Mute => return Sign::Face(Face::Text("M")),
            Window::Solo => return Sign::Face(Face::Text("S")),
            Window::RenameTrack => Icon::Rename,
            Window::TrackColors => Icon::Grid,
            Window::PageBreak => return Sign::Face(Face::Break),
            Window::MoveTrackUp => Icon::MoveUp,
            Window::MoveTrackDown => Icon::MoveDown,
            Window::Monitor => Icon::Speaker,
            Window::VolumeLane
            | Window::PanLane
            | Window::PointTable(LaneKind::Volume | LaneKind::Pan) => Icon::Mixer,
            Window::TempoLane | Window::PointTable(LaneKind::Tempo) => {
                return Sign::Face(Face::Tempo);
            }
            Window::HideLanes => Icon::Grid,
            Window::EditPanel | Window::PanelSizes => Icon::PanelLeft,
        };
        Sign::Icon(icon)
    }

    /// The group it is in.
    pub(super) fn group(self) -> &'static str {
        match self {
            Window::Harmonic | Window::PalmMutes | Window::LetRing | Window::Fingering => "Note",
            Window::Staff(_) | Window::BarLengths => "Bar",
            Window::SoundChain
            | Window::Tuning
            | Window::KitRoom
            | Window::Mute
            | Window::Solo
            | Window::RenameTrack
            | Window::MoveTrackUp
            | Window::MoveTrackDown
            | Window::Monitor
            | Window::VolumeLane
            | Window::PanLane
            | Window::TempoLane
            | Window::PointTable(_)
            | Window::HideLanes => "Track",
            Window::Metronome
            | Window::CountIn
            | Window::CountInFourFour
            | Window::BlinkOnBeat
            | Window::Loop
            | Window::ReturnOnStop
            | Window::HearVoice
            | Window::SpeedTrainer
            | Window::FixedTempo => "Play",
            Window::Video
            | Window::Theme(_)
            | Window::Pages(_)
            | Window::LargerInterface
            | Window::SmallerInterface
            | Window::NormalInterface
            | Window::TrackGrid
            | Window::TrackPanel
            | Window::EditPanel
            | Window::SyncStrip
            | Window::PanelSizes
            | Window::ScoreViews
            | Window::SectionLayout => "View",
            Window::ImportMidi
            | Window::ImportMusicXml
            | Window::ImportTuxGuitar
            | Window::OpenLink
            | Window::ShareLink
            | Window::Export(_)
            | Window::TransparentImages
            | Window::Stems
            | Window::SaveTemplate
            | Window::Compare
            | Window::LinkAudio
            | Window::AudioInFile
            | Window::LinkVideo
            | Window::UnlinkAudio
            | Window::UnlinkVideo
            | Window::ClearRecent
            | Window::SongInfo
            | Window::ChordList
            | Window::Diagrams
            | Window::BarNumbers(_)
            | Window::LyricPlace(_)
            | Window::TabStems(_)
            | Window::Dynamics
            | Window::SlideText
            | Window::ConcertTone
            | Window::StandardReading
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
            Window::Plugins | Window::Compare | Window::Monitor | Window::BatchConvert => desktop,
            Window::Export(format) => format.available(),
            Window::SaveTemplate => self.can_save_template(),
            Window::Stems => ExportFormat::Audio(gscore_audio::AudioFileFormat::Wav).available(),
            Window::LinkVideo | Window::Video => self.video.available(),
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
            Window::ClearRecent => {
                let none = self.settings.recent_files.is_empty();
                none.then_some("No recent files")
            }
            Window::FixedTempo if self.playback.follows_media() => {
                Some("The recording or video sets the tempo")
            }
            Window::Tuner
            | Window::ReturnOnStop
            | Window::BlinkOnBeat
            | Window::TransparentImages
            | Window::SpeedTrainer
            | Window::Notifications
            | Window::Theme(_)
            | Window::Pages(_)
            | Window::LargerInterface
            | Window::SmallerInterface
            | Window::NormalInterface
            | Window::Logs
            | Window::About
            | Window::BatchConvert
            | Window::Shortcuts
            | Window::Plugins
            | Window::EditorSettings
            | Window::MetronomeSettings
            | Window::AudioSettings
            | Window::InputSettings
            | Window::MidiSettings
            | Window::Tool(_)
            | Window::ImportMidi
            | Window::ImportMusicXml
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
                let tab = self.tabs.get(self.active);
                match window {
                    Window::Harmonic if snapshot.note_targets.is_empty() => Some(NEEDS_NOTE),
                    Window::Tuning | Window::Monitor if self.on_drums() => Some("Not for drums"),
                    Window::PageBreak if snapshot.measure.get() == 0 => {
                        Some("The first bar always starts a page")
                    }
                    Window::MoveTrackUp if tab.is_none_or(|tab| tab.track == 0) => {
                        Some("It is the first track")
                    }
                    Window::MoveTrackDown
                        if tab.is_none_or(|tab| {
                            tab.track.saturating_add(1) >= tab.document.song().track_count()
                        }) =>
                    {
                        Some("It is the last track")
                    }
                    Window::HideLanes if tab.is_none_or(|tab| tab.lanes.is_empty()) => {
                        Some("None are shown")
                    }
                    Window::KitRoom if !self.on_drums() => Some("Only for drums"),
                    Window::SectionLayout
                        if tab.is_none_or(|tab| {
                            section_start(tab.document.song(), snapshot.measure).is_none()
                        }) =>
                    {
                        Some("The bar is in no section")
                    }
                    Window::Export(ExportFormat::Selection)
                        if tab.is_none_or(|tab| tab.document.editor().selection().is_none()) =>
                    {
                        Some("Select some bars first")
                    }
                    Window::Video | Window::UnlinkVideo if !self.links_video() => {
                        Some("Link a video first")
                    }
                    Window::AudioInFile => self.recording_in_file().1,
                    Window::UnlinkAudio | Window::RecordingChain if !self.links_recording() => {
                        Some("No audio is linked")
                    }
                    Window::LinkVideo if !self.links_recording() => Some("Link audio first"),
                    Window::FixedTempo => None,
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

    /// The lane that `window` shows or hides.
    fn lane_of(&self, window: Window) -> Option<OpenLane> {
        let track = self.tabs.get(self.active)?.track;
        match window {
            Window::VolumeLane => Some(OpenLane::of_track(track, LaneKind::Volume)),
            Window::PanLane => Some(OpenLane::of_track(track, LaneKind::Pan)),
            Window::TempoLane => Some(OpenLane::TEMPO),
            Window::PointTable(LaneKind::Tempo) => Some(OpenLane::TEMPO),
            Window::PointTable(kind) => Some(OpenLane::of_track(track, kind)),
            _ => None,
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

    /// Whether the score starts a page at the cursor's bar, and the command that switches it.
    fn page_break_here(&self) -> Option<(bool, Command)> {
        let tab = self.tabs.get(self.active)?;
        let at = tab.document.editor().cursor();
        let shown = tab.shown_tracks();
        let now = super::score_view::shown_break(tab.document.song(), at.track, at.measure, &shown);
        let command = Command::SetSystemBreak {
            track: at.track,
            measure: at.measure,
            kind: super::edit_staff::page_break_switched(now),
        };
        Some((now == gscore_model::SystemBreak::Page, command))
    }

    /// Whether a switch is on; `None` for a window.
    pub(super) fn window_is_on(&self, window: Window) -> Option<bool> {
        let tab = self.tabs.get(self.active);
        let track = |on: fn(&gscore_model::TrackView<'_>) -> bool| {
            let tab = tab?;
            let index = gscore_model::TrackIndex::new(tab.track);
            tab.document.song().track(index).map(|track| on(&track))
        };
        let page = |on: &dyn Fn(&gscore_model::PageSetup) -> bool| {
            tab.map(|tab| on(&tab.document.song().page_setup()))
        };
        match window {
            Window::Theme(theme) => Some(self.view.theme == theme),
            Window::Pages(view) => Some(self.view.score_view == view),
            Window::Video => Some(self.links_video() && !self.video.hidden),
            Window::TrackGrid => Some(self.view.show_track_grid),
            Window::TrackPanel => Some(self.view.show_track_panel),
            Window::EditPanel => Some(self.view.show_edit_panel),
            Window::AudioInFile => Some(self.recording_in_file().0),
            Window::SyncStrip => Some(self.view.show_sync_strip),
            Window::Tool(tool) => Some(self.note_tools.is_open(tool)),
            Window::Metronome => Some(self.playback.metronome()),
            Window::CountIn => Some(self.playback.count_in()),
            Window::CountInFourFour => Some(self.playback.count_in_kind().four_four),
            Window::BlinkOnBeat => Some(self.settings.blink_on_beat),
            Window::TransparentImages => Some(self.settings.transparent_images),
            Window::Loop => Some(self.playback.loop_selection()),
            Window::PageBreak => self.page_break_here().map(|(on, _)| on),
            Window::ReturnOnStop => Some(self.settings.return_on_stop),
            Window::ChordList => page(&|setup| setup.chord_list),
            Window::Diagrams => page(&|setup| setup.diagrams),
            Window::BarNumbers(numbers) => page(&|setup| setup.bar_numbers == numbers),
            Window::LyricPlace(place) => page(&|setup| setup.lyrics == place),
            Window::TabStems(place) => {
                let voice = self.document()?.editor().cursor().voice;
                page(&|setup| setup.tab_voices.get(voice.get()) == Some(&place))
            }
            Window::Dynamics => page(&|setup| setup.dynamics),
            Window::SlideText => page(&|setup| setup.slide_text),
            Window::ConcertTone => page(&|setup| setup.concert_tone),
            Window::StandardReading => page(&|setup| setup.standard_reading),
            Window::HearVoice => tab.map(|tab| tab.one_voice),
            Window::SpeedTrainer => Some(self.playback.trainer().enabled),
            Window::FixedTempo => tab.map(|tab| tab.fixed_tempo.is_some()),
            Window::Mute => track(|track| track.is_muted()),
            Window::Solo => track(|track| track.is_soloed()),
            #[cfg(not(target_arch = "wasm32"))]
            Window::Monitor => tab.map(|tab| self.live_input.monitored(tab.id) == Some(tab.track)),
            Window::VolumeLane | Window::PanLane | Window::TempoLane => {
                let lane = self.lane_of(window)?;
                tab.map(|tab| tab.lanes.contains(&lane))
            }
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
        let on = self.window_is_on(window) == Some(true);
        let settings = |app: &mut Self, page: SettingsTab| {
            app.open_settings_window();
            if let Some(window) = &mut app.settings_window {
                window.tab = page;
            }
        };
        match window {
            Window::Tuner => self.open_tuner(),
            Window::Transpose => self.open_transpose(),
            Window::PalmMutes => self.open_note_marks(gscore_edit::NoteMark::PalmMute),
            Window::LetRing => self.open_note_marks(gscore_edit::NoteMark::LetRing),
            Window::Fingering => self.open_fingering(),
            Window::BarLengths => self.open_bar_lengths(),
            Window::Tool(tool) => self.toggle_note_tool(tool),
            Window::Updates => self.check_for_updates(ctx),
            Window::Logs => self.open_logs(),
            Window::About => self.open_about(),
            Window::BatchConvert => self.open_batch_convert(),
            Window::Shortcuts => self.open_shortcut_editor(),
            #[cfg(not(target_arch = "wasm32"))]
            Window::Plugins => self.open_plugin_list(),
            #[cfg(target_arch = "wasm32")]
            Window::Plugins => {}
            Window::SongInfo => settings(self, SettingsTab::Song),
            Window::PageLayout => self.open_page_settings(),
            Window::EditorSettings => settings(self, SettingsTab::Editor),
            Window::MetronomeSettings => settings(self, SettingsTab::Metronome),
            Window::AudioSettings => settings(self, SettingsTab::Audio),
            Window::InputSettings => self.open_input_settings(),
            Window::MidiSettings => self.open_midi_settings(),
            Window::SoundChain => self.open_sound_chain(track),
            Window::MasterChain => self.open_master_chain_window(),
            Window::RecordingChain => self.open_recording_chain_window(),
            Window::ReverbBus => self.open_reverb_bus_window(),
            Window::CompressorBus => self.open_compressor_bus_window(),
            Window::ChorusBus => self.open_chorus_bus_window(),
            Window::Tuning => self.open_tuning_dialog(track),
            Window::KitRoom => self.open_sound_chain_room(track),
            Window::ScoreViews => self.open_score_views(),
            Window::SectionLayout => {
                let at = snapshot
                    .zip(self.tabs.get(self.active))
                    .and_then(|(at, tab)| section_start(tab.document.song(), at.measure));
                if let Some(at) = at {
                    self.open_section_layout(at);
                }
            }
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
            Window::ImportMusicXml => self.ask_import_musicxml(ctx),
            Window::ImportTuxGuitar => self.ask_import_tuxguitar(ctx),
            Window::OpenLink => self.ask_open_share_link(),
            Window::ShareLink => self.share_link_active(ctx),
            Window::Export(format) => self.ask_export(format, ctx),
            Window::SaveTemplate => self.ask_save_template(),
            Window::Stems => self.open_stems_window(),
            #[cfg(not(target_arch = "wasm32"))]
            Window::Compare => self.pick_song_to_compare(ctx),
            #[cfg(target_arch = "wasm32")]
            Window::Compare => {}
            Window::LinkAudio => self.link_recording(ctx),
            Window::AudioInFile => self.save_recording_in_file(!on),
            Window::LinkVideo => self.ask_for_video(),
            Window::Video => self.video.hidden = !self.video.hidden,
            Window::UnlinkAudio => self.ask_unlink_recording(),
            Window::UnlinkVideo => self.unlink_video(),
            Window::ClearRecent => {
                self.settings.clear_recent_files();
                self.save_settings();
            }
            Window::Theme(theme) => self.view.theme = theme,
            Window::Pages(view) => self.view.score_view = view,
            Window::LargerInterface => self.view.interface_larger(),
            Window::SmallerInterface => self.view.interface_smaller(),
            Window::NormalInterface => self.view.set_interface_zoom(1.0),
            Window::TrackGrid => self.view.show_track_grid = !self.view.show_track_grid,
            Window::TrackPanel => self.view.show_track_panel = !self.view.show_track_panel,
            Window::EditPanel => self.view.show_edit_panel = !self.view.show_edit_panel,
            Window::SyncStrip => {
                self.view.show_sync_strip = !self.view.show_sync_strip;
                self.save_settings();
            }
            Window::PanelSizes => self.reset_panel_sizes(),
            Window::Metronome => self.set_metronome(!on),
            Window::CountIn => self.set_count_in(!on),
            Window::CountInFourFour => self.set_count_in_four_four(!on),
            Window::BlinkOnBeat => {
                self.settings.blink_on_beat = !on;
                self.save_settings();
            }
            Window::TransparentImages => {
                self.settings.transparent_images = !on;
                self.save_settings();
            }
            Window::Loop => self.set_loop_selection(!on),
            Window::ReturnOnStop => self.set_return_on_stop(!on),
            Window::ChordList
            | Window::Diagrams
            | Window::BarNumbers(_)
            | Window::LyricPlace(_)
            | Window::TabStems(_)
            | Window::Dynamics
            | Window::SlideText
            | Window::ConcertTone
            | Window::StandardReading => {
                let song = self.document().map(|document| document.song());
                if let Some(mut setup) = song.map(|song| song.page_setup()) {
                    match window {
                        Window::ChordList => setup.chord_list = !on,
                        Window::Diagrams => setup.diagrams = !on,
                        Window::BarNumbers(numbers) => setup.bar_numbers = numbers,
                        Window::LyricPlace(place) => setup.lyrics = place,
                        Window::TabStems(place) => {
                            let cursor = self.document().map(|document| document.editor().cursor());
                            let voice = cursor.map_or(0, |cursor| cursor.voice.get());
                            if let Some(own) = setup.tab_voices.get_mut(voice) {
                                *own = place;
                            }
                        }
                        Window::Dynamics => setup.dynamics = !on,
                        Window::ConcertTone => setup.concert_tone = !on,
                        Window::StandardReading => setup.standard_reading = !on,
                        _ => setup.slide_text = !on,
                    }
                    self.apply_command(Command::SetPageSetup { setup }, false);
                }
            }
            Window::HearVoice => {
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.one_voice = !on;
                }
            }
            Window::SpeedTrainer => {
                let trainer = self.playback.trainer();
                self.set_speed_trainer(crate::playback::SpeedTrainer {
                    enabled: !on,
                    ..trainer
                });
            }
            Window::FixedTempo => {
                let song = self.document().map(|document| document.song().tempo());
                let bpm = song.filter(|_| !on);
                self.set_fixed_tempo(bpm);
            }
            Window::Notifications => self.inbox.open = true,
            Window::Mute => self.apply_command(
                Command::SetTrackMute {
                    track: gscore_model::TrackIndex::new(track),
                    mute: !on,
                },
                false,
            ),
            Window::Solo => self.apply_command(
                Command::SetTrackSolo {
                    track: gscore_model::TrackIndex::new(track),
                    solo: !on,
                },
                false,
            ),
            Window::TrackColors => self.open_track_colors(),
            Window::RenameTrack => self.apply_grid_action(GridAction::TrackProperties { track }),
            Window::PageBreak => {
                if let Some((_, command)) = self.page_break_here() {
                    self.apply_command(command, false);
                }
            }
            Window::MoveTrackUp | Window::MoveTrackDown => {
                let to = if window == Window::MoveTrackUp {
                    track.saturating_sub(1)
                } else {
                    track.saturating_add(1)
                };
                self.apply_grid_action(GridAction::CommandShowing {
                    command: Command::MoveTrack {
                        from: gscore_model::TrackIndex::new(track),
                        to: gscore_model::TrackIndex::new(to),
                    },
                    track: to,
                });
            }
            Window::Monitor => self.apply_grid_action(GridAction::ToggleMonitor { track }),
            Window::PointTable(_) => {
                if let Some(lane) = self.lane_of(window) {
                    self.apply_grid_action(GridAction::PointTable(lane));
                }
            }
            Window::VolumeLane | Window::PanLane | Window::TempoLane => {
                if let Some(lane) = self.lane_of(window) {
                    self.apply_grid_action(GridAction::ToggleLane(lane));
                    // A lane is drawn in the grid, not in the mixer.
                    self.view.show_track_grid = true;
                    self.view.grid_mixer = false;
                }
            }
            Window::HideLanes => self.apply_grid_action(GridAction::HideLanes),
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
        "barre" => &[("Open the barre window…", Action(ActionId::EditBarre))],
        "rasgueado" => &[(
            "Open the rasgueado window…",
            Action(ActionId::ToggleRasgueado),
        )],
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
        "let_ring" | "set_let_rings" => &[("Let many notes ring…", Open(Window::LetRing))],
        "fix_bars" => &[("Open the window to fill bars…", Open(Window::BarLengths))],
        "transpose" | "transpose_passage" => {
            &[("Open the transpose window…", Open(Window::Transpose))]
        }
        "frets" | "refinger" => &[("Open the fingering window…", Open(Window::Fingering))],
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
        "key" | "set_key_signature" | "set_concert_tone" => &[(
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
        "set_system_break" => &[("Page break before this bar", Open(Window::PageBreak))],
        "set_line_rules"
        | "set_line_base"
        | "set_section_line_rules"
        | "set_line_bars"
        | "take_file_lines"
        | "set_bars_per_system"
        | "set_score_line_break" => &[("Open the views and layouts…", Open(Window::ScoreViews))],
        "set_page_setup" | "set_page_line" => {
            &[("Open the page layout…", Open(Window::PageLayout))]
        }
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
        "set_track_capo"
        | "set_track_strings"
        | "set_track_tuning"
        | "set_track_string_pitch"
        | "set_track_tuning_name" => &[("Open the tuning window…", Open(Window::Tuning))],
        "set_track_written_pitch" | "set_track_instrument" => {
            &[("Open the track's properties", Open(Window::RenameTrack))]
        }
        "insert_track" => &[("Open the new track window…", Action(ActionId::AddTrack))],
        "set_score_view" | "delete_score_view" => {
            &[("Open the views and layouts…", Open(Window::ScoreViews))]
        }
        "set_sound_switch"
        | "remove_sound_switch"
        | "set_midi_point"
        | "remove_midi_point"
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
        "set_mix_point" | "remove_mix_point" => &[
            (
                "Open the volume points…",
                Open(Window::PointTable(LaneKind::Volume)),
            ),
            (
                "Open the pan points…",
                Open(Window::PointTable(LaneKind::Pan)),
            ),
        ],
        "set_tempo_point" | "remove_tempo_point" | "set_tempo_label" => &[(
            "Open the tempo points…",
            Open(Window::PointTable(LaneKind::Tempo)),
        )],
        "set_track_volume" | "set_track_pan" | "set_track_reverb" | "set_track_chorus"
        | "set_master_volume" | "set_master_pan" => {
            &[("Show or hide the mixer", Action(ActionId::ToggleMixer))]
        }
        _ => &[],
    }
}
