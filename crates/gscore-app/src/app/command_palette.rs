//! The command palette: one field that finds actions, commands with values, windows, songs
//! and places in the score.

use std::path::PathBuf;

use egui::text::{LayoutJob, TextFormat};
use egui::{Align2, Color32, FontFamily, FontId, Key, Modifiers, vec2};
use gscore_edit::{ACTIONS, Action, ActionId, Command, Cursor, Selection, VoiceAction};
use gscore_model::{Dynamic, MeasureIndex, TrackIndex};

use super::command_search::{Goal, Landmark, Sign, find, landmarks, normalize};
use super::command_values::{self, Offer};
use super::command_windows::{Editor, NEEDS_NOTE, Window};
use super::edit_palette::{PaletteSnapshot, dot_face, note_face, palette_position};
use super::icons::{self, Icon};
use super::tab::TabId;
use super::tiles::Face;
use super::tone_picker::PickerChoice;
use super::{GuitarScoreApp, edit_effects, editing, style, tile_faces};
use crate::fonts::BOLD;
use crate::state::MeasureSelection;

/// How high a row is.
const ROW: f32 = 32.0;

/// The groups of the rows, as the empty field lists them: "note effect:" shows only that
/// one's.
const GROUPS: &[(&str, &str, Sign)] = &[
    (
        "Go",
        "Sections, tracks, songs and bars",
        Sign::Icon(Icon::NextBar),
    ),
    (
        "Note effect",
        "Bends, slides, vibrato, harmonics",
        Sign::Face(Face::BendMore),
    ),
    (
        "Beat effect",
        "Strokes, fades, slap, whammy bar",
        Sign::Face(Face::Crescendo),
    ),
    (
        "Note",
        "Lengths, ties, rests, dynamics",
        Sign::Icon(Icon::Notes),
    ),
    (
        "Bar",
        "Repeats, tempo, signatures, sections",
        Sign::Face(Face::RepeatEnd),
    ),
    ("Track", "Sound, tuning, lyrics", Sign::Icon(Icon::Band)),
    ("Edit", "Copy, paste, select, undo", Sign::Icon(Icon::Copy)),
    ("Play", "Playback and speed", Sign::Icon(Icon::Play)),
    ("File", "Open, save, export, share", Sign::Icon(Icon::Open)),
    ("View", "Panels, zoom, mixer", Sign::Icon(Icon::Eye)),
    (
        "Tool",
        "Tuner, transpose, settings, updates",
        Sign::Icon(Icon::Settings),
    ),
    (
        "Command",
        "Every command of gscore-cli edit",
        Sign::Icon(Icon::Sections),
    ),
];

/// Where the palette's top is, and how high it is with a full list.
const TOP: f32 = 72.0;
const FULL_HEIGHT: f32 = 440.0;
/// What stands above and below its list: title, field and margins.
const AROUND_LIST: f32 = 134.0;

#[derive(Debug, Default)]
pub(super) struct Palette {
    query: String,
    selected: usize,
    shown: bool,
    /// What was chosen and asks for a value, each with what stood in the field before (the
    /// last one asks now).
    steps: Vec<(Ask, String)>,
    /// The song's places, once they were listed.
    landmarks: Option<Vec<Landmark>>,
    /// Where the score stood before the places in the list were shown.
    origin: Option<Origin>,
    /// Whether it stands low, clear of the edit the score shows. It stays there until it
    /// closes.
    low: bool,
    /// How high its list may be to end above that edit, once it would have covered it.
    room: Option<f32>,
    /// Where it ended on the screen when it was drawn last.
    bottom: f32,
}

/// What a second step asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Ask {
    /// The value of the command this line starts.
    Value(String),
    /// An open or a recent song.
    Song,
    /// A tone preset for the shown track.
    Tone,
}

/// A place in the score to come back to.
#[derive(Debug, Clone)]
struct Origin {
    tab: TabId,
    places: gscore_edit::CursorState,
    cursor: Cursor,
    selection: Option<Selection>,
    bars: Option<MeasureSelection>,
    track: usize,
}

impl Palette {
    /// The palette asking for an open or a recent song.
    pub(super) fn songs() -> Self {
        Self {
            steps: vec![(Ask::Song, String::new())],
            ..Self::default()
        }
    }

    /// Lets what was chosen ask for its value.
    fn ask(&mut self, ask: Ask) {
        let before = std::mem::take(&mut self.query);
        self.steps.push((ask, before));
        self.selected = 0;
        self.shown = false;
    }

    /// Goes back to where the last one was chosen.
    fn back(&mut self) {
        if let Some((_, before)) = self.steps.pop() {
            self.query = before;
            self.selected = 0;
            self.shown = false;
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) enum Choice {
    Action(ActionId),
    Dynamic(Dynamic),
    Window(Window),
    /// A command with its value, as typed ("bend 1/4"): it runs at the cursor.
    Line(String),
    /// A command that still needs a value: choosing it asks for that.
    Start(String),
    /// Asks which song to go to.
    Song,
    /// Asks which tone plays the track.
    AskTone,
    Tone(PickerChoice),
    /// How much a recorded drum kit's hits stray from the written ones.
    Humanize(gscore_play::Humanize),
    Tab(TabId),
    Open(PathBuf),
    Goal(Goal),
    /// Puts this in the field: a group to look through.
    Fill(String),
    /// A line to read: what is wrong with the value typed so far, or what a command takes.
    Problem,
}

impl Choice {
    /// How the settings keep it, for what is offered again: songs and places are found by
    /// name. A window is kept by its name and forgotten when that changes.
    pub(super) fn saved(&self) -> Option<String> {
        Some(match self {
            Choice::Action(id) => format!("action {}", id.id()),
            Choice::Dynamic(value) => format!("dynamic {}", value.id()),
            Choice::Window(window) => format!("window {}", window.names().0),
            Choice::Line(line) => format!("line {line}"),
            _ => return None,
        })
    }

    pub(super) fn from_saved(text: &str) -> Option<Self> {
        let (kind, name) = text.split_once(' ')?;
        match kind {
            "action" => ActionId::from_id(name).map(Choice::Action),
            "dynamic" => Dynamic::from_id(name).map(Choice::Dynamic),
            "window" => Window::all()
                .find(|window| window.names().0 == name)
                .map(Choice::Window),
            "line" => Some(Choice::Line(name.to_owned())),
            _ => None,
        }
    }
}

struct Row {
    choice: Choice,
    /// The group before the label, empty for none.
    group: &'static str,
    label: String,
    detail: String,
    /// Whether `detail` is keys.
    keys: bool,
    sign: Option<Sign>,
    /// The label's characters that were searched for.
    marks: Vec<usize>,
    /// Other words that find it.
    words: String,
    /// How far back it stands among equally good rows.
    tier: u8,
    score: u32,
    /// The heading above it, where the list has some.
    heading: Option<&'static str>,
    /// Why it cannot be chosen now: it is greyed and says so.
    off: Option<&'static str>,
}

impl Row {
    fn new(choice: Choice, group: &'static str, label: impl Into<String>) -> Self {
        Row {
            choice,
            group,
            label: label.into(),
            detail: String::new(),
            keys: false,
            sign: None,
            marks: Vec::new(),
            words: String::new(),
            tier: 0,
            score: 0,
            heading: None,
            off: None,
        }
    }

    fn offered(offer: Offer) -> Self {
        let (choice, label, detail) = match offer {
            Offer::Ready {
                line,
                label,
                detail,
            } => (Choice::Line(line), label, detail),
            Offer::Start {
                text,
                label,
                example,
            } => (Choice::Start(text), label, example),
            Offer::Problem(problem) => (Choice::Problem, problem, String::new()),
        };
        Row {
            detail,
            ..Row::new(choice, "", label)
        }
    }

    fn landmark(landmark: &Landmark) -> Self {
        Row {
            detail: landmark.detail.clone(),
            sign: Some(landmark.sign),
            tier: 1,
            ..Row::new(Choice::Goal(landmark.goal), "Go", landmark.label.clone())
        }
    }

    /// Keeps the row when it matches `query`, with its score and what to highlight.
    fn matching(mut self, query: &str) -> Option<Self> {
        // The group's words find it too, but are no name of its own.
        let words = format!("{}, in {}", self.words, self.group);
        let found = find(query, &self.label, &words)?;
        self.score = found.score;
        self.marks = found.marks;
        Some(self)
    }
}

/// The group that `query` starts with ("note eff: slide") and the rest. A group need not be
/// written out.
fn in_group(query: &str) -> Option<(String, &str)> {
    let (group, rest) = query.split_once(':')?;
    let group = normalize(group);
    (!group.is_empty()
        && GROUPS
            .iter()
            .any(|(name, _, _)| name.to_lowercase().starts_with(&group)))
    .then_some((group, rest))
}

/// The group of an action.
fn group(id: ActionId) -> &'static str {
    if let Some(item) = edit_effects::fx_item(id) {
        return if item.fx.on_note() {
            "Note effect"
        } else {
            "Beat effect"
        };
    }
    if id.voice_action().is_some() {
        return "Voice";
    }
    match id {
        ActionId::CursorLeft
        | ActionId::CursorRight
        | ActionId::CursorUpString
        | ActionId::CursorDownString
        | ActionId::CursorLineUp
        | ActionId::CursorLineDown
        | ActionId::PreviousMeasure
        | ActionId::NextMeasure
        | ActionId::PreviousSection
        | ActionId::NextSection
        | ActionId::PreviousTrack
        | ActionId::NextTrack
        | ActionId::CursorHome
        | ActionId::CursorEnd
        | ActionId::CursorMeasureStart
        | ActionId::CursorMeasureEnd
        | ActionId::NextTab
        | ActionId::PreviousTab
        | ActionId::PreviousChange
        | ActionId::NextChange => "Go",
        ActionId::SelectAll
        | ActionId::SelectHome
        | ActionId::SelectEnd
        | ActionId::SelectLeft
        | ActionId::SelectRight
        | ActionId::SelectBeat
        | ActionId::SelectLineUp
        | ActionId::SelectLineDown
        | ActionId::Copy
        | ActionId::CopyAllTracks
        | ActionId::Cut
        | ActionId::Paste
        | ActionId::PasteAround
        | ActionId::Undo
        | ActionId::Redo
        | ActionId::ShowHistory => "Edit",
        ActionId::InsertMeasure
        | ActionId::DeleteMeasure
        | ActionId::EditSection
        | ActionId::KeySignature
        | ActionId::TimeSignature
        | ActionId::Fermata => "Bar",
        ActionId::AddTrack
        | ActionId::SoundAutomation
        | ActionId::EditLyrics
        | ActionId::ToggleTransposition
        | ActionId::TransposeUpSemitone
        | ActionId::TransposeDownSemitone
        | ActionId::TransposeUpOctave
        | ActionId::TransposeDownOctave => "Track",
        ActionId::PlayPause | ActionId::PlayFromStart | ActionId::Stop => "Play",
        ActionId::Save
        | ActionId::SaveAll
        | ActionId::SaveAs
        | ActionId::NewSong
        | ActionId::OpenFile
        | ActionId::Print
        | ActionId::CloseTab
        | ActionId::CloseAll
        | ActionId::Quit => "File",
        ActionId::ZoomIn
        | ActionId::ZoomOut
        | ActionId::ZoomReset
        | ActionId::ScrollPageUp
        | ActionId::ScrollPageDown
        | ActionId::ToggleFullscreen
        | ActionId::ToggleMixer
        | ActionId::ToggleDesignMode
        | ActionId::ResetDesign
        | ActionId::TogglePracticeView
        | ActionId::ToggleHighlightsShown
        | ActionId::ToggleMultitrack => "View",
        ActionId::OpenSettings | ActionId::CommandPalette => "Tool",
        _ => "Note",
    }
}

/// The picture of an action, as its tile or toolbar button shows it.
fn sign(id: ActionId) -> Option<Sign> {
    if let Some(item) = edit_effects::fx_item(id) {
        return Some(Sign::Face(item.face));
    }
    Some(match id {
        ActionId::NoteWhole => Sign::Face(note_face(1)),
        ActionId::NoteHalf => Sign::Face(note_face(2)),
        ActionId::NoteQuarter => Sign::Face(note_face(4)),
        ActionId::NoteEighth => Sign::Face(note_face(8)),
        ActionId::NoteSixteenth => Sign::Face(note_face(16)),
        ActionId::NoteThirtySecond => Sign::Face(note_face(32)),
        ActionId::NoteSixtyFourth => Sign::Face(note_face(64)),
        ActionId::ToggleDot => Sign::Face(dot_face(1)),
        ActionId::ToggleDoubleDot => Sign::Face(dot_face(2)),
        ActionId::MakeRest | ActionId::StepRest => Sign::Face(super::edit_palette::REST_FACE),
        ActionId::ToggleTie => Sign::Face(Face::Tie),
        ActionId::TieBeat => Sign::Face(Face::BeatTie),
        ActionId::NoteToHigherString | ActionId::FretToHigherString => {
            Sign::Face(Face::ToString { higher: true })
        }
        ActionId::NoteToLowerString | ActionId::FretToLowerString => {
            Sign::Face(Face::ToString { higher: false })
        }
        ActionId::EditBeatText => Sign::Face(Face::BeatText),
        ActionId::EditLyrics => Sign::Face(Face::Text("Ly")),
        ActionId::EditSection => Sign::Face(Face::Section),
        ActionId::KeySignature => Sign::Face(Face::KeySig),
        ActionId::TimeSignature => Sign::Face(Face::TimeSig),
        ActionId::Fermata => Sign::Face(Face::Fermata),
        ActionId::ToggleDesignMode | ActionId::ResetDesign => Sign::Face(Face::Design),
        ActionId::TrillOther => return sign(ActionId::ToggleTrill),
        ActionId::TremoloOther => return sign(ActionId::ToggleTremoloPicking),
        ActionId::PlayPause => Sign::Icon(Icon::Play),
        ActionId::PlayFromStart | ActionId::CursorHome => Sign::Icon(Icon::ToStart),
        ActionId::CursorEnd => Sign::Icon(Icon::ToEnd),
        ActionId::Stop => Sign::Icon(Icon::Stop),
        ActionId::PreviousMeasure | ActionId::PreviousSection => Sign::Icon(Icon::PreviousBar),
        ActionId::NextMeasure | ActionId::NextSection => Sign::Icon(Icon::NextBar),
        ActionId::Save | ActionId::SaveAll | ActionId::SaveAs => Sign::Icon(Icon::Save),
        ActionId::OpenFile => Sign::Icon(Icon::Open),
        ActionId::NewSong => Sign::Icon(Icon::NewSong),
        ActionId::Print => Sign::Icon(Icon::Print),
        ActionId::CloseTab | ActionId::CloseAll | ActionId::Quit => Sign::Icon(Icon::WindowClose),
        ActionId::Copy | ActionId::CopyAllTracks => Sign::Icon(Icon::Copy),
        ActionId::Paste | ActionId::PasteAround => Sign::Icon(Icon::Paste),
        ActionId::Undo => Sign::Icon(Icon::Undo),
        ActionId::Redo => Sign::Icon(Icon::Redo),
        ActionId::ShowHistory => Sign::Icon(Icon::History),
        ActionId::ZoomIn => Sign::Icon(Icon::ZoomIn),
        ActionId::ZoomOut => Sign::Icon(Icon::ZoomOut),
        ActionId::ToggleMixer => Sign::Icon(Icon::Mixer),
        ActionId::ToggleHighlightsShown => Sign::Icon(Icon::Eye),
        ActionId::ToggleFullscreen => Sign::Icon(Icon::WindowMaximize),
        ActionId::TogglePracticeView => Sign::Icon(Icon::Notes),
        ActionId::ToggleMultitrack | ActionId::PreviousTrack | ActionId::NextTrack => {
            Sign::Icon(Icon::Band)
        }
        ActionId::OpenSettings => Sign::Icon(Icon::Settings),
        ActionId::AddTrack | ActionId::InsertMeasure | ActionId::InsertBeat => {
            Sign::Icon(Icon::Add)
        }
        ActionId::Delete | ActionId::DeleteBeat | ActionId::DeleteMeasure | ActionId::ClearNote => {
            Sign::Icon(Icon::Delete)
        }
        ActionId::SoundAutomation => Sign::Icon(Icon::StompBox),
        ActionId::ToggleStepEntry => Sign::Icon(Icon::StepEntry),
        id if id.voice_action().is_some() => match id.voice_action() {
            Some(VoiceAction::Move(_)) => Sign::Face(Face::ToVoice { swap: false }),
            Some(VoiceAction::Swap(_)) => Sign::Face(Face::ToVoice { swap: true }),
            _ => Sign::Icon(Icon::Voices),
        },
        ActionId::TransposeUpSemitone
        | ActionId::TransposeDownSemitone
        | ActionId::TransposeUpOctave
        | ActionId::TransposeDownOctave
        | ActionId::ToggleTransposition => Sign::Icon(Icon::TuningFork),
        _ => return None,
    })
}

/// Other names people look for an action by.
fn other_names(id: ActionId) -> &'static str {
    match id {
        ActionId::ToggleCrescendo => "hairpin, louder, swell",
        ActionId::ToggleDecrescendo => "hairpin, diminuendo, softer",
        ActionId::ToggleWahOpen => "wah-wah, wahwah, pedal",
        ActionId::ToggleWahClosed => "wah-wah, wahwah, pedal",
        ActionId::TogglePalmMute => "pm, p.m.",
        ActionId::EditBarre => "bar chord, capo, finger",
        ActionId::ToggleRasgueado => "rasguado, flamenco, strum, roll",
        ActionId::ToggleGolpeFinger | ActionId::ToggleGolpeThumb => "tap body, flamenco",
        ActionId::ToggleUpperMordent | ActionId::ToggleLowerMordent => "ornament, pralltriller",
        ActionId::ToggleTurn | ActionId::ToggleInvertedTurn => "ornament, gruppetto",
        ActionId::ChangeAccidental => "enharmonic, respell, sharp flat",
        ActionId::ToggleSharp | ActionId::ToggleFlat | ActionId::ToggleNatural => {
            "accidental, enharmonic"
        }
        ActionId::ToggleDoubleSharp | ActionId::ToggleDoubleFlat => "accidental, enharmonic",
        ActionId::ToggleSustainPedal => "piano, damper, ped",
        ActionId::RemoveHighlight | ActionId::ToggleHighlightsShown => "color, mark, marker",
        ActionId::ToggleTimer => "time, minutes, seconds, clock",
        ActionId::ToggleSlashed => "rhythm slash, slashed beat",
        ActionId::ToggleStemUp | ActionId::ToggleStemDown => "stem direction, flip",
        ActionId::ToggleBeamJoin => "beaming, connect",
        ActionId::ToggleBeamSplit | ActionId::ToggleBeamSplitSecondary => "beaming, split",
        ActionId::ToggleLetRing => "lr, sustain",
        ActionId::ToggleHammer => "ho, po, legato",
        ActionId::ToggleDeadNote => "muted note, x",
        ActionId::ToggleGhostNote => "parentheses",
        ActionId::ToggleShiftSlide | ActionId::ToggleLegatoSlide => "glissando, gliss",
        ActionId::TogglePinchHarmonic => "ph, squeal",
        ActionId::ToggleNaturalHarmonic => "nh, flageolet",
        ActionId::ToggleArtificialHarmonic => "ah",
        ActionId::ToggleWhammy => "tremolo bar, dive, dip",
        ActionId::ToggleTremoloPicking => "fast picking",
        ActionId::MakeRest => "silence, pause",
        ActionId::ToggleTie => "hold, held note",
        ActionId::ToggleMultivoice => "multivoice, all voices, layers, unlock",
        id if id.voice_action().is_some() => "voices, layer, bass line, second voice",
        ActionId::NoteToHigherString => "string up, other string, fingering, same pitch",
        ActionId::NoteToLowerString => "string down, other string, fingering, same pitch",
        ActionId::FretToHigherString => "string up, other string, same shape, shift riff",
        ActionId::FretToLowerString => "string down, other string, same shape, shift riff",
        ActionId::EditSection => "marker, rehearsal mark, verse, chorus",
        ActionId::OpenSettings => "preferences, options, configuration",
        ActionId::PlayPause => "start",
        ActionId::PlayFromStart => "restart",
        ActionId::ShowHistory => "undo list, changes",
        ActionId::ToggleFullscreen => "fullscreen",
        ActionId::ToggleMixer => "faders, volume",
        ActionId::SoundAutomation => "sound change, tone change",
        ActionId::ToggleMultitrack => "multitrack, full score",
        ActionId::NoteEighth => "8th note, quaver",
        ActionId::NoteQuarter => "4th note, crotchet",
        ActionId::ToggleDot => "dot",
        ActionId::InsertMeasure => "insert bar, add bar",
        ActionId::DeleteMeasure => "delete bar, remove bar",
        ActionId::EditChordDiagram => "chord shape",
        ActionId::Quit => "exit",
        _ => "",
    }
}

/// An action's words in the palette: the tiles that open an editor say so.
fn action_label(id: ActionId) -> &'static str {
    match id {
        ActionId::ToggleBend => "Bend editor…",
        ActionId::ToggleWhammy => "Whammy bar editor…",
        ActionId::GraceNote => "Grace note…",
        _ => id.label(),
    }
}

/// Puts the text cursor of the search field behind its `text`.
fn cursor_to_end(ctx: &egui::Context, field: egui::Id, text: &str) {
    let mut state = egui::TextEdit::load_state(ctx, field).unwrap_or_default();
    let end = egui::text::CCursor::new(text.chars().count());
    state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::one(end)));
    state.store(ctx, field);
}

/// What the palette shows for what is in the field.
struct Listing {
    title: String,
    /// The line under the field.
    hint: String,
    rows: Vec<Row>,
}

impl GuitarScoreApp {
    /// The rows for the palette as it stands.
    fn listing(&self, palette: &mut Palette, snapshot: Option<&PaletteSnapshot>) -> Listing {
        let title = "Command palette".to_owned();
        match palette.steps.last() {
            Some((Ask::Song, _)) => {
                let query = normalize(&palette.query);
                let rows = self.song_rows().into_iter();
                let rows = rows.filter_map(|row| row.matching(&query));
                return Listing {
                    title: "Go: Tab or recent song".to_owned(),
                    hint: "An open song, or one opened lately".to_owned(),
                    // To look through: the newest first.
                    rows: if query.is_empty() {
                        rows.collect()
                    } else {
                        sorted(rows, &[])
                    },
                };
            }
            Some((Ask::Tone, _)) => {
                let query = normalize(&palette.query);
                let rows = self.tone_rows().into_iter();
                let rows = rows.filter_map(|row| row.matching(&query));
                return Listing {
                    title: "Track: Tone preset".to_owned(),
                    hint: "What the shown track sounds like at the cursor".to_owned(),
                    rows: if query.is_empty() {
                        rows.collect()
                    } else {
                        sorted(rows, &[])
                    },
                };
            }
            Some((Ask::Value(line), _)) => {
                if let Some(listing) = self.ask_for_value(line, &palette.query, snapshot) {
                    return listing;
                }
            }
            None => {}
        }
        let query = palette.query.trim().to_owned();
        if let Some(bar) = query.strip_prefix(':') {
            return Listing {
                title,
                hint: String::new(),
                rows: self.bar_rows(bar, palette.origin.as_ref()),
            };
        }
        if let Some(name) = query.strip_prefix('@') {
            let query = normalize(name);
            let mut rows: Vec<Row> = Vec::new();
            for landmark in self.landmarks(palette) {
                let row = Row {
                    group: "",
                    heading: query.is_empty().then_some(landmark.heading),
                    ..Row::landmark(landmark)
                };
                rows.extend(row.matching(&query));
            }
            if !query.is_empty() {
                rows.sort_by_key(|row| row.score);
            }
            let hint = if self.document().is_none() {
                "Open a song first"
            } else {
                "Sections, tracks, tempo and time changes, texts"
            };
            return Listing {
                title,
                hint: hint.to_owned(),
                rows,
            };
        }
        if query.is_empty() {
            return Listing {
                title,
                hint: "@ places in the song   : bar number   ? everything".to_owned(),
                rows: self.start_rows(snapshot),
            };
        }
        Listing {
            title,
            hint: String::new(),
            rows: self.found_rows(&query, palette, snapshot),
        }
    }

    /// The empty field's rows: what was used last, then the groups to look through.
    fn start_rows(&self, snapshot: Option<&PaletteSnapshot>) -> Vec<Row> {
        let mut rows = Vec::new();
        let recent = self.recent_choices();
        if !recent.is_empty() {
            let every = self.every_row(snapshot);
            for choice in recent {
                let row = if let Choice::Line(line) = &choice {
                    let ready =
                        self.with_place(snapshot, |place| command_values::ready(line, place));
                    Some(match ready {
                        Some(ready) => Row {
                            detail: line.clone(),
                            ..Row::offered(ready)
                        },
                        None => Row {
                            off: Some(if snapshot.is_none() {
                                self.no_song()
                            } else {
                                "Not possible here"
                            }),
                            ..Row::new(choice.clone(), "", line.clone())
                        },
                    })
                } else {
                    every
                        .iter()
                        .find(|row| row.choice == choice)
                        .map(|row| Row {
                            detail: row.detail.clone(),
                            keys: row.keys,
                            sign: row.sign,
                            off: row.off,
                            ..Row::new(choice.clone(), row.group, row.label.clone())
                        })
                };
                rows.extend(row.map(|row| Row {
                    heading: Some("Recent"),
                    ..row
                }));
            }
        }
        let heading = Some("Groups");
        for (name, what, sign) in GROUPS {
            rows.push(Row {
                detail: (*what).to_owned(),
                sign: Some(*sign),
                heading,
                ..Row::new(Choice::Fill(format!("{name}: ")), "", format!("{name}:"))
            });
        }
        rows
    }

    /// What was run last, newest first.
    fn recent_choices(&self) -> Vec<Choice> {
        let saved = self.settings.recent_commands.iter();
        saved.filter_map(|text| Choice::from_saved(text)).collect()
    }

    /// Runs `run` with the open song's cursor and selection.
    fn with_place<T>(
        &self,
        snapshot: Option<&PaletteSnapshot>,
        run: impl FnOnce(&command_values::Place<'_>) -> Option<T>,
    ) -> Option<T> {
        let tab = self.tabs.get(self.active)?;
        run(&command_values::Place {
            song: tab.document.song(),
            snapshot: snapshot?,
            selection: palette_position(&self.playback, tab).1,
        })
    }

    /// The rows that `query` finds, and what it does when it is a whole command.
    fn found_rows(
        &self,
        query: &str,
        palette: &mut Palette,
        snapshot: Option<&PaletteSnapshot>,
    ) -> Vec<Row> {
        let within = in_group(query);
        let (all, group, wanted) = match (&within, query.strip_prefix('?')) {
            (Some((group, rest)), _) => (true, Some(group.as_str()), normalize(rest)),
            (None, Some(rest)) => (true, None, normalize(rest)),
            (None, None) => (false, None, normalize(query)),
        };
        let mut rows = self.every_row(snapshot);
        rows.extend(self.song_rows());
        // To look through, "track:" has the command that lists them.
        if !wanted.is_empty() {
            rows.extend(self.tone_rows().into_iter().map(|row| Row {
                heading: None,
                detail: format!("tone preset, {}", row.detail),
                ..row
            }));
            rows.extend(self.humanize_rows());
        }
        if group.is_some_and(|group| "go".starts_with(group)) {
            rows.extend(self.landmarks(palette).iter().map(Row::landmark));
        }
        if let Some(group) = group {
            // "note:" is the notes only, not their effects.
            let exact = GROUPS
                .iter()
                .any(|(name, _, _)| name.to_lowercase() == group);
            rows.retain(|row| {
                let own = row.group.to_lowercase();
                if exact {
                    own == group
                } else {
                    own.starts_with(group)
                }
            });
        }
        let found = rows.into_iter().filter_map(|row| row.matching(&wanted));
        let mut found = if all && wanted.is_empty() {
            // To look through: by kind, each in its own order.
            let mut found: Vec<Row> = found.collect();
            found.sort_by_key(|row| (row.off.is_some(), row.tier));
            found
        } else {
            sorted(found, &self.recent_choices())
        };
        if all {
            return found;
        }
        // A command typed in full comes first, then the windows that do more.
        let Some(typed) =
            self.with_place(snapshot, |place| Some(command_values::typed(query, place)))
        else {
            return found;
        };
        let mut rows = Vec::new();
        match typed.offer {
            Some(Offer::Problem(problem)) => {
                if found.iter().all(|row| row.off.is_some()) {
                    rows.extend(self.editor_rows(typed.editors, snapshot));
                    rows.push(Row::offered(Offer::Problem(problem)));
                    for line in typed.help {
                        rows.push(Row::offered(Offer::Problem(line)));
                    }
                }
            }
            Some(offer) => {
                rows.push(Row::offered(offer));
                rows.extend(self.editor_rows(typed.editors, snapshot));
            }
            None => {}
        }
        found.retain(|row| rows.iter().all(|own| own.choice != row.choice));
        let problems = rows
            .iter()
            .position(|row| row.choice == Choice::Problem)
            .unwrap_or(rows.len());
        let tail = rows.split_off(problems);
        rows.extend(found);
        rows.extend(tail);
        rows
    }

    /// Why the action `id` cannot run now, if it cannot.
    fn action_off(&self, id: ActionId, snapshot: Option<&PaletteSnapshot>) -> Option<&'static str> {
        let Some(tab) = self.tabs.get(self.active) else {
            let runs = id != ActionId::CloseTab && editing::needs_no_song(Action::Plain(id));
            return (!runs).then(|| self.no_song());
        };
        if tab.is_diff() || tab.is_merge() {
            let runs = editing::comparison_action(id, tab.is_merge());
            return (!runs).then(|| self.no_song());
        }
        let editor = tab.document.editor();
        match id {
            ActionId::PreviousChange | ActionId::NextChange => {
                return Some("Only in a comparison");
            }
            ActionId::Undo if !editor.can_undo() => return Some("Nothing to undo"),
            ActionId::Redo if !editor.can_redo() => return Some("Nothing to redo"),
            _ if id.step_entry_only() && !editor.step_entry() => {
                return Some("Only in step entry");
            }
            ActionId::EnterNote => {
                let there = editor.staff_cursor().map(|own| own.string.is_some());
                return match there {
                    None => Some("Only on standard notation"),
                    Some(true) => Some("The note is there already"),
                    Some(false) => None,
                };
            }
            _ => {}
        }
        let snapshot = snapshot?;
        match id.voice_action() {
            Some(VoiceAction::Move(to) | VoiceAction::Swap(to)) if to == snapshot.cursor.voice => {
                return Some("The cursor is in that voice");
            }
            Some(VoiceAction::Swap(to)) if snapshot.swap_problem(to).is_some() => {
                return Some("Neither voice has notes there");
            }
            Some(VoiceAction::Move(_)) if snapshot.note_targets.is_empty() => {
                return Some(NEEDS_NOTE);
            }
            _ => {}
        }
        if let Some(step) = id.string_step() {
            return match &snapshot.string_move(step).1 {
                Some(why) if why == NEEDS_NOTE => Some(NEEDS_NOTE),
                Some(_) => Some("Cannot be played there"),
                None => None,
            };
        }
        let item = edit_effects::fx_item(id)?;
        if item.fx.turns_stem() && !snapshot.stems_turn {
            return Some(NEEDS_NOTATION);
        }
        effect_off(item.fx.on_note(), snapshot)
    }

    /// Everything the palette offers but songs and places; what cannot run now is off.
    fn every_row(&self, snapshot: Option<&PaletteSnapshot>) -> Vec<Row> {
        let mut rows = Vec::new();
        for info in ACTIONS {
            let id = info.action;
            if id == ActionId::CommandPalette || id.has_fixed_keys() {
                continue;
            }
            let keys = self.keymap.keys_text(id);
            let mut label = action_label(id).to_owned();
            if snapshot.and_then(|s| edit_effects::action_is_on(id, s)) == Some(true) {
                label.push_str("  (on)");
            }
            rows.push(Row {
                words: format!(
                    "{keys}, {}, {}, {}",
                    info.label,
                    normalize(info.id),
                    other_names(id)
                ),
                detail: keys,
                keys: true,
                sign: sign(id),
                tier: 3,
                off: self.action_off(id, snapshot),
                ..Row::new(Choice::Action(id), group(id), label)
            });
        }
        let off = match snapshot {
            None => Some(self.no_song()),
            Some(snapshot) => (!snapshot.dynamics.available()).then_some(NEEDS_NOTE),
        };
        for value in Dynamic::ALL {
            rows.push(Row {
                words: format!("{}, {}, dynamics", value.id(), value.name()),
                detail: value.id().to_owned(),
                tier: 3,
                off,
                ..Row::new(
                    Choice::Dynamic(value),
                    "Note",
                    format!("Dynamic {} ({})", value.id(), value.name()),
                )
            });
        }
        for window in Window::all() {
            if !self.has_window(window) {
                continue;
            }
            let (mut label, words) = window.names();
            if self.window_is_on(window) == Some(true) {
                label.push_str("  (on)");
            }
            rows.push(Row {
                words: words.to_owned(),
                sign: Some(window.sign()),
                tier: 2,
                off: self.window_off(window, snapshot),
                ..Row::new(Choice::Window(window), window.group(), label)
            });
        }
        for entry in command_values::catalogue() {
            let off = match (snapshot, entry.group) {
                (None, _) => Some(self.no_song()),
                (Some(snapshot), "Note effect") if !entry.on_bar => effect_off(true, snapshot),
                (Some(snapshot), "Beat effect")
                    if !snapshot.stems_turn
                        && matches!(&entry.offer, Offer::Start { text, .. } if text == "stem ") =>
                {
                    Some(NEEDS_NOTATION)
                }
                (Some(snapshot), "Beat effect") => effect_off(false, snapshot),
                _ => None,
            };
            rows.push(Row {
                group: entry.group,
                words: entry.words,
                sign: entry.sign,
                tier: if entry.by_id { 6 } else { 0 },
                off,
                ..Row::offered(entry.offer)
            });
        }
        rows.push(Row {
            words: "sound, tone, program, instrument, amp, change".to_owned(),
            sign: Some(Sign::Icon(Icon::StompBox)),
            off: snapshot.is_none().then(|| self.no_song()),
            ..Row::new(Choice::AskTone, "Track", "Tone preset…")
        });
        rows.push(Row {
            words: "song, tab, switch, open recent, go to".to_owned(),
            sign: Some(Sign::Icon(Icon::Open)),
            ..Row::new(Choice::Song, "Go", "Tab or recent song…")
        });
        rows
    }

    /// The tone presets for the shown track, under the headings of its panel.
    fn tone_rows(&self) -> Vec<Row> {
        let Some(tab) = self.tabs.get(self.active) else {
            return Vec::new();
        };
        if tab.is_diff() || tab.is_merge() {
            return Vec::new();
        }
        let row = |row: super::tone_picker::PickerRow| Row {
            detail: if row.selected {
                "in use".to_owned()
            } else if row.default {
                "default".to_owned()
            } else {
                row.group.unwrap_or_default().to_owned()
            },
            words: row.hint,
            tier: 5,
            heading: row.group,
            ..Row::new(Choice::Tone(row.choice), "Track", row.label)
        };
        self.sound_rows(tab.track).into_iter().map(row).collect()
    }

    /// The Humanize knobs' marks, for a drum track.
    fn humanize_rows(&self) -> Vec<Row> {
        use gscore_play::Humanize;
        let Some(tab) = self.tabs.get(self.active) else {
            return Vec::new();
        };
        let player = self.track_player(tab.track);
        let Some(now) = player.filter(super::track_engine::TrackPlayer::can_humanize) else {
            return Vec::new();
        };
        let now = now.humanize;
        let row = |humanize: Humanize, label: String| Row {
            detail: if humanize == now {
                "in use".to_owned()
            } else {
                "drum kit".to_owned()
            },
            words: "drums, kit, samples, human, late, velocity".to_owned(),
            tier: 5,
            ..Row::new(Choice::Humanize(humanize), "Track", label)
        };
        let mut rows = vec![row(Humanize::default(), "Humanize off".to_owned())];
        rows.extend([0, 5, 10, 15, 20, 30].map(|timing| {
            let label = format!("Humanize timing {timing} ms");
            row(Humanize { timing, ..now }, label)
        }));
        let marks = [0, 25, 50, 75, 100];
        rows.extend(marks.map(|strength| {
            let label = format!("Humanize strength {strength} %");
            row(Humanize { strength, ..now }, label)
        }));
        rows.extend(marks.map(|hands| {
            let label = format!("Humanize hands {hands} %");
            row(Humanize { hands, ..now }, label)
        }));
        rows
    }

    /// The open tabs, and the recent songs that are not open. A tab is found by its title
    /// and its file's name.
    fn song_rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        for (index, tab) in self.tabs.iter().enumerate() {
            let what = if index == self.active {
                "this tab"
            } else {
                "open tab"
            };
            let title = tab.display_title();
            let file = tab
                .document
                .path()
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .filter(|name| *name != title);
            rows.push(Row {
                detail: file
                    .as_ref()
                    .map_or_else(|| what.to_owned(), |file| format!("{file}, {what}")),
                words: file.unwrap_or_default(),
                sign: Some(Sign::Icon(Icon::Notes)),
                tier: 4,
                ..Row::new(Choice::Tab(tab.id), "Go", title)
            });
        }
        for path in self.settings.recent_songs() {
            if self.tabs.iter().any(|tab| tab.document.path() == path) {
                continue;
            }
            let name = path.file_name().map_or_else(
                || path.display().to_string(),
                |name| name.to_string_lossy().into_owned(),
            );
            rows.push(Row {
                detail: "recent song".to_owned(),
                sign: Some(Sign::Icon(Icon::Open)),
                tier: 5,
                ..Row::new(Choice::Open(path.clone()), "Go", name)
            });
        }
        rows
    }

    /// The song's places, found once while the palette is open.
    fn landmarks<'a>(&self, palette: &'a mut Palette) -> &'a [Landmark] {
        palette.landmarks.get_or_insert_with(|| {
            self.tabs
                .get(self.active)
                .filter(|tab| !tab.is_diff() && !tab.is_merge())
                .map(|tab| landmarks(tab.document.song()))
                .unwrap_or_default()
        })
    }

    /// `:45` is a bar, `:+8` and `:-4` count from the cursor's.
    fn bar_rows(&self, typed: &str, origin: Option<&Origin>) -> Vec<Row> {
        let Some(tab) = self
            .tabs
            .get(self.active)
            .filter(|tab| !tab.is_diff() && !tab.is_merge())
        else {
            return vec![Row::new(Choice::Problem, "", "Open a song first")];
        };
        let count = tab.document.song().measure_count();
        let cursor = origin.map_or_else(|| tab.document.editor().cursor(), |from| from.cursor);
        let here = cursor.measure.get();
        let typed = typed.trim();
        let number = |text: &str| text.trim().parse::<usize>().ok();
        let bar = if let Some(on) = typed.strip_prefix('+') {
            number(on).map(|on| here.saturating_add(on).min(count.saturating_sub(1)))
        } else if let Some(back) = typed.strip_prefix('-') {
            number(back).map(|back| here.saturating_sub(back))
        } else {
            number(typed)
                .and_then(|bar| bar.checked_sub(1))
                .filter(|&bar| bar < count)
        };
        match bar {
            Some(bar) => {
                let section = (0..=bar)
                    .rev()
                    .find_map(|at| tab.document.song().section(MeasureIndex::new(at)));
                vec![Row {
                    detail: section.map_or_else(String::new, |section| section.title),
                    sign: Some(Sign::Icon(Icon::NextBar)),
                    ..Row::new(
                        Choice::Goal(Goal::Bar(bar)),
                        "",
                        format!("Go to bar {}", bar.saturating_add(1)),
                    )
                }]
            }
            None => vec![Row::new(
                Choice::Problem,
                "",
                format!(
                    "A bar from 1 to {count} (now in bar {}), or +8 or -4 to move on or back",
                    here.saturating_add(1)
                ),
            )],
        }
    }

    /// The rows of the windows beside a command.
    fn editor_rows(
        &self,
        editors: &'static [(&'static str, Editor)],
        snapshot: Option<&PaletteSnapshot>,
    ) -> Vec<Row> {
        let row = |(label, editor): &(&'static str, Editor)| {
            let (choice, sign, off) = match editor {
                Editor::Action(id) => (
                    Choice::Action(*id),
                    sign(*id),
                    self.action_off(*id, snapshot),
                ),
                Editor::Window(window) => (
                    Choice::Window(*window),
                    Some(window.sign()),
                    self.window_off(*window, snapshot),
                ),
            };
            Row {
                sign,
                off,
                ..Row::new(choice, "", *label)
            }
        };
        editors.iter().map(row).collect()
    }

    /// What the chosen command `line` asks for, with the rows for what is `typed`.
    fn ask_for_value(
        &self,
        line: &str,
        typed: &str,
        snapshot: Option<&PaletteSnapshot>,
    ) -> Option<Listing> {
        let step = self.with_place(snapshot, |place| {
            Some(command_values::step(line, typed, place))
        })?;
        let (problems, offers): (Vec<Offer>, Vec<Offer>) = step
            .offers
            .into_iter()
            .partition(|offer| matches!(offer, Offer::Problem(_)));
        let mut rows: Vec<Row> = offers.into_iter().map(Row::offered).collect();
        rows.extend(self.editor_rows(step.editors, snapshot));
        rows.extend(problems.into_iter().map(Row::offered));
        Some(Listing {
            title: step.title,
            hint: step.ask,
            rows,
        })
    }

    /// Shows the place of the row under the arrows in the score; the first time, it notes
    /// where the score stood.
    fn preview_goal(&mut self, palette: &mut Palette, goal: Option<Goal>) {
        let Some(goal) = goal else {
            self.back_to_origin(palette);
            return;
        };
        // While playing, the score follows the music.
        if self.playback.state() == gscore_play::PlayState::Playing {
            return;
        }
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let origin = palette.origin.get_or_insert_with(|| Origin {
            tab: tab.id,
            places: tab.document.editor().places(),
            cursor: tab.document.editor().cursor(),
            selection: tab.document.editor().selection(),
            bars: tab.selection,
            track: tab.track,
        });
        let cursor = goal_cursor(goal, origin.cursor);
        if tab.document.editor().cursor() != cursor {
            tab.document.editor_mut().set_cursor(cursor);
            tab.track = cursor.track.get();
            tab.turn_to_cursor = true;
        }
    }

    /// Puts the score back where it stood before places were shown.
    fn back_to_origin(&mut self, palette: &mut Palette) {
        let Some(origin) = palette.origin.take() else {
            return;
        };
        if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == origin.tab) {
            let editor = tab.document.editor_mut();
            editor.restore_cursors(origin.places);
            editor.set_selection(origin.selection);
            tab.selection = origin.bars;
            tab.track = origin.track;
            tab.turn_to_cursor = true;
        }
    }

    /// Shows in the score what `choice` would change, silently; nothing is edited. Without a
    /// choice, or for one the score does not show, the song is shown as it is. Returns
    /// whether the score changed.
    fn preview_choice(
        &mut self,
        choice: Option<&Choice>,
        snapshot: Option<&PaletteSnapshot>,
    ) -> bool {
        let still = self.playback.state() != gscore_play::PlayState::Playing;
        let mut commands = match (choice, snapshot) {
            (Some(Choice::Line(line)), Some(snapshot)) if still => self.line_edits(line, snapshot),
            (Some(Choice::Dynamic(value)), Some(snapshot)) if still => {
                snapshot.dynamics.commands(*value)
            }
            // Effects, note lengths and ties, as their keys would set them.
            (Some(Choice::Action(id)), Some(_)) if still && id.is_palette() => {
                self.palette_action_edits(*id)
            }
            // The fingering window shows its edit in the same way.
            _ if still => self.fingering_preview(),
            _ => Vec::new(),
        };
        if commands.iter().all(is_only_heard) {
            commands.clear();
        }
        let mut changed = false;
        for (index, tab) in self.tabs.iter_mut().enumerate() {
            let commands = if index == self.active && !tab.document.is_read_only() {
                let shown = tab.shown_tracks();
                let song = tab.document.song();
                std::mem::take(&mut commands)
                    .into_iter()
                    .map(|command| super::score_view::for_score(command, song, &shown))
                    .collect()
            } else {
                Vec::new()
            };
            changed |= tab.document.set_preview(commands);
        }
        changed
    }

    fn go_to(&mut self, goal: Goal) {
        let Some(cursor) = self.document().map(|document| document.editor().cursor()) else {
            return;
        };
        match goal {
            Goal::Track(track) => self.move_cursor_to(track, cursor.measure.get()),
            Goal::Bar(bar) => self.place_cursor_at(cursor.track.get(), bar),
            Goal::Beat(at) => {
                self.place_cursor_at(at.track.get(), at.measure.get());
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    let cursor = tab.document.editor().cursor();
                    let cursor = goal_cursor(goal, cursor);
                    tab.document.editor_mut().set_cursor(cursor);
                }
            }
        }
    }

    pub(super) fn show_command_palette(&mut self, ctx: &egui::Context) {
        let Some(mut palette) = self.command_palette.take() else {
            if self.preview_choice(None, None) {
                ctx.request_repaint();
            }
            return;
        };
        // A close request or a file dialog can arrive while searching.
        if self.dialog.is_some() || self.tasks.dialog_open() {
            self.back_to_origin(&mut palette);
            self.preview_choice(None, None);
            return;
        }
        let snapshot = self
            .tabs
            .get(self.active)
            .filter(|tab| !tab.is_diff() && !tab.is_merge())
            .map(|tab| PaletteSnapshot::of_tab(&self.playback, tab).in_score_of(tab));
        let field = egui::Id::unique("command-search");
        let (up, down, complete, enter, cancel) = ctx.input_mut(|input| {
            let mut take = |key| input.consume_key(Modifiers::NONE, key);
            (
                take(Key::ArrowUp),
                take(Key::ArrowDown),
                take(Key::Tab),
                take(Key::Enter),
                take(Key::Escape),
            )
        });
        // Backspace in the empty field goes back to the list of commands.
        if palette.query.is_empty()
            && !palette.steps.is_empty()
            && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Backspace))
        {
            palette.back();
            cursor_to_end(ctx, field, &palette.query);
        }
        let mut chosen = None;
        let mut goal = None;
        let mut shown = None;
        let mut close = cancel;
        let id = egui::Id::unique("command-palette");
        let screen = ctx.content_rect();
        let previewing = self
            .document()
            .is_some_and(crate::document::Document::is_previewing);
        // At the top, so the score stays in sight below; on a small screen in the middle.
        // It makes way for an edit it would cover.
        let area = if screen.height() > 560.0 {
            let lowest = (screen.height() - FULL_HEIGHT - 12.0).max(TOP);
            let beat = self
                .tabs
                .get(self.active)
                .and_then(|tab| tab.cursor_on_screen);
            if previewing
                && !palette.low
                && let Some(beat) = beat.filter(|beat| screen.intersects(*beat))
                && palette.bottom > beat.top() - 20.0
            {
                // A shorter list is enough where the beat is far down; else it moves.
                let room = beat.top() - 30.0 - screen.top() - TOP - AROUND_LIST;
                if room >= ROW * 3.0 {
                    palette.room = Some(palette.room.map_or(room, |old| old.min(room)));
                } else {
                    palette.low = beat.center().y < screen.top() + lowest;
                }
            }
            let low = ctx.animate_bool_with_time(id.with("low"), palette.low, 0.15);
            let top = egui::lerp(TOP..=lowest, low);
            egui::Modal::default_area(id).anchor(Align2::CENTER_TOP, vec2(0.0, top))
        } else {
            egui::Modal::default_area(id)
        };
        let modal = egui::Modal::new(id)
            .area(area)
            // Never dimmed: the score shows places and edits for some rows only, and would
            // flicker on the way through the list.
            .backdrop_color(Color32::TRANSPARENT)
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                ui.set_width((screen.width() - 32.0).clamp(180.0, 560.0));
                let title = self.listing(&mut palette, snapshot.as_ref()).title;
                close |= style::window_title_bar(ui, &title, &mut None);
                egui::Frame::new().inner_margin(12).show(ui, |ui| {
                    ctx.memory_mut(|m| m.request_focus(field));
                    let search = ui.add(
                        egui::TextEdit::singleline(&mut palette.query)
                            .id(field)
                            .char_limit(1000)
                            .desired_width(f32::INFINITY)
                            .margin(egui::Margin::symmetric(8, 6))
                            .hint_text(if palette.steps.is_empty() {
                                "Search, or type a command: bar 12, bend 1/4, repeat 10"
                            } else {
                                "Type a value or choose one (Backspace goes back)"
                            }),
                    );
                    if search.changed() {
                        palette.selected = 0;
                    }
                    let Listing { hint, rows, .. } = self.listing(&mut palette, snapshot.as_ref());
                    let last = rows
                        .iter()
                        .filter(|row| row.choice != Choice::Problem)
                        .count()
                        .saturating_sub(1);
                    palette.selected = palette.selected.min(last);
                    if down {
                        palette.selected = if palette.selected == last {
                            0
                        } else {
                            palette.selected.saturating_add(1)
                        };
                    } else if up {
                        palette.selected = palette.selected.checked_sub(1).unwrap_or(last);
                    }
                    if let Some(row) = rows.get(palette.selected) {
                        if let Choice::Goal(place) = row.choice {
                            goal = Some(place);
                        }
                        // Not before something was looked for: opening it changes nothing.
                        let looking = !palette.query.is_empty()
                            || !palette.steps.is_empty()
                            || palette.selected > 0;
                        if looking && row.off.is_none() {
                            shown = Some(row.choice.clone());
                        }
                        if row.off.is_some() {
                            // It says why it does nothing.
                        } else if enter && row.choice != Choice::Problem {
                            chosen = Some(row.choice.clone());
                        } else if complete {
                            match &row.choice {
                                // It asks for more: go on to that.
                                Choice::Start(_)
                                | Choice::Song
                                | Choice::AskTone
                                | Choice::Fill(_) => {
                                    chosen = Some(row.choice.clone());
                                }
                                Choice::Problem => {}
                                Choice::Line(line) => {
                                    let own = match palette.steps.last() {
                                        Some((Ask::Value(start), _)) => {
                                            line.strip_prefix(start.as_str()).unwrap_or(line)
                                        }
                                        _ => line,
                                    };
                                    palette.query = own.to_owned();
                                }
                                _ => {
                                    let sign = if palette.query.starts_with('@') {
                                        "@"
                                    } else {
                                        ""
                                    };
                                    let name = row.label.trim_end_matches("  (on)");
                                    let name = name.trim_end_matches('…');
                                    palette.query = format!("{sign}{name}");
                                }
                            }
                            cursor_to_end(ctx, field, &palette.query);
                            palette.selected = 0;
                            ctx.request_repaint();
                        }
                    }
                    ui.add_space(6.0);
                    if !hint.is_empty() {
                        ui.weak(&hint);
                        ui.add_space(4.0);
                    }
                    let moved = !palette.shown || up || down || search.changed() || complete;
                    let height = (screen.height() - 200.0).clamp(60.0, 330.0);
                    let height = palette.room.map_or(height, |room| height.min(room));
                    egui::ScrollArea::vertical()
                        .max_height(height)
                        // The window would else keep the height of a shorter list.
                        .min_scrolled_height(height)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            if rows.is_empty() && palette.steps.is_empty() {
                                ui.weak("No matching commands here");
                            }
                            let mut heading = None;
                            for (index, row) in rows.iter().enumerate() {
                                if row.heading.is_some() && row.heading != heading {
                                    heading = row.heading;
                                    ui.add_space(4.0);
                                    ui.small(heading.unwrap_or_default());
                                }
                                if row.choice == Choice::Problem {
                                    ui.weak(&row.label);
                                    continue;
                                }
                                let selected = index == palette.selected;
                                let response = show_row(ui, row, selected);
                                if selected && moved {
                                    response.scroll_to_me(None);
                                }
                                if response.clicked() && row.off.is_none() {
                                    chosen = Some(row.choice.clone());
                                }
                            }
                        });
                    palette.shown = true;
                });
            });
        palette.bottom = modal.response.rect.bottom();
        // What needs a value asks for it next; a group fills the field.
        let next = match &chosen {
            Some(Choice::Start(line)) => Some(Ask::Value(line.clone())),
            Some(Choice::Song) => Some(Ask::Song),
            Some(Choice::AskTone) => Some(Ask::Tone),
            _ => None,
        };
        if let Some(next) = next {
            palette.ask(next);
            cursor_to_end(ctx, field, "");
            ctx.request_repaint();
            chosen = None;
        }
        if let Some(Choice::Fill(text)) = &chosen {
            palette.query.clone_from(text);
            palette.selected = 0;
            palette.shown = false;
            cursor_to_end(ctx, field, text);
            ctx.request_repaint();
            chosen = None;
        }
        close |= modal.should_close();
        if !close && chosen.is_none() {
            let before = palette.origin.is_some();
            self.preview_goal(&mut palette, goal);
            let changed = self.preview_choice(shown.as_ref(), snapshot.as_ref());
            if changed || before != palette.origin.is_some() {
                ctx.request_repaint();
            }
            self.command_palette = Some(palette);
            return;
        }
        ctx.memory_mut(|m| m.surrender_focus(field));
        ctx.request_repaint();
        self.back_to_origin(&mut palette);
        self.preview_choice(None, None);
        if !close && let Some(chosen) = chosen {
            self.run_choice(chosen, snapshot.as_ref(), ctx);
        }
    }

    fn run_choice(
        &mut self,
        chosen: Choice,
        snapshot: Option<&PaletteSnapshot>,
        ctx: &egui::Context,
    ) {
        if let Some(saved) = chosen.saved() {
            self.settings.add_recent_command(saved);
            self.save_settings();
        }
        match chosen {
            Choice::Action(id) => self.perform_action(Action::Plain(id), ctx),
            Choice::Window(window) => self.open_window(window, snapshot, ctx),
            Choice::Dynamic(value) => {
                if let Some(snapshot) = snapshot {
                    self.apply_commands(snapshot.dynamics.commands(value));
                }
            }
            Choice::Line(line) => {
                if let Some(snapshot) = snapshot {
                    self.run_command_line(&line, snapshot);
                }
            }
            Choice::Tab(id) => {
                if let Some(index) = self.tabs.iter().position(|tab| tab.id == id) {
                    self.switch_tab(index);
                }
            }
            Choice::Open(path) => self.open(path, ctx),
            Choice::Goal(goal) => self.go_to(goal),
            Choice::Tone(choice) => {
                if let Some(track) = self.tabs.get(self.active).map(|tab| tab.track) {
                    self.choose_sound(track, choice);
                }
            }
            Choice::Humanize(humanize) => {
                if let Some(track) = self.tabs.get(self.active).map(|tab| tab.track) {
                    self.set_humanize(track, humanize);
                }
            }
            Choice::Start(_)
            | Choice::Song
            | Choice::AskTone
            | Choice::Fill(_)
            | Choice::Problem => {}
        }
    }
}

/// Whether the score looks the same after `command`: it is about the mix or the sound.
fn is_only_heard(command: &Command) -> bool {
    match command {
        Command::SetTrackSound { .. }
        | Command::AddTrackSound { .. }
        | Command::RenameTrackSound { .. }
        | Command::SetTrackSoundProgram { .. }
        | Command::DeleteTrackSound { .. }
        | Command::MoveTrackSound { .. }
        | Command::SetMixPoint { .. }
        | Command::SwitchMixPoints { .. }
        | Command::RemoveMixPoint { .. }
        | Command::SetMasterPoint { .. }
        | Command::SwitchMasterPoints { .. }
        | Command::RemoveMasterPoint { .. }
        | Command::SetSongSound { .. }
        | Command::SetSongMedia { .. }
        | Command::SetTrackVolume { .. }
        | Command::SetTrackPan { .. }
        | Command::SetTrackReverb { .. }
        | Command::SetTrackChorus { .. }
        | Command::SetTrackLetRing { .. }
        | Command::SetTrackMute { .. }
        | Command::SetTrackSolo { .. }
        | Command::SetTrackProgram { .. }
        | Command::SetMasterVolume { .. }
        | Command::SetMasterPan { .. }
        | Command::SetTrackColor { .. }
        | Command::SetTrackSymbol { .. }
        | Command::SetTransposeActive { .. } => true,
        Command::Batch { commands } => commands.iter().all(is_only_heard),
        _ => false,
    }
}

/// The cursor at `goal`, from where it was.
fn goal_cursor(goal: Goal, from: Cursor) -> Cursor {
    match goal {
        Goal::Track(track) => Cursor {
            track: TrackIndex::new(track),
            ..Cursor {
                measure: from.measure,
                ..Cursor::start(from.track)
            }
        },
        Goal::Bar(bar) => Cursor {
            measure: MeasureIndex::new(bar),
            voice: gscore_model::VoiceIndex::new(0),
            beat: gscore_model::BeatIndex::new(0),
            ..from
        },
        Goal::Beat(at) => Cursor {
            track: at.track,
            staff: at.staff,
            measure: at.measure,
            voice: at.voice,
            beat: at.beat,
            string: 1,
        },
    }
}

/// Why an effect on notes, or on beats, cannot be set.
/// Why a stem cannot be turned.
const NEEDS_NOTATION: &str = "Needs standard notation";

fn effect_off(on_note: bool, snapshot: &PaletteSnapshot) -> Option<&'static str> {
    if on_note {
        snapshot.note_targets.is_empty().then_some(NEEDS_NOTE)
    } else {
        snapshot.beats.is_empty().then_some("Needs a beat")
    }
}

/// What can run first, the best matches before others; among equals what was used lately, then the shorter name.
fn sorted(rows: impl Iterator<Item = Row>, recent: &[Choice]) -> Vec<Row> {
    let mut rows: Vec<Row> = rows.collect();
    rows.sort_by_cached_key(|row| {
        // The commands by id and the song names stand back a little.
        let back = u32::from(row.tier.saturating_sub(3)).saturating_mul(3);
        let used = recent
            .iter()
            .position(|choice| *choice == row.choice)
            .unwrap_or(usize::MAX);
        (
            row.off.is_some(),
            row.score.saturating_add(back),
            used,
            row.label.chars().count(),
            row.tier,
            row.label.clone(),
        )
    });
    rows
}

/// Draws a row: its picture, its group and label with the searched letters marked, and its
/// keys or a hint at the right.
fn show_row(ui: &mut egui::Ui, row: &Row, selected: bool) -> egui::Response {
    let tokens = style::tokens(ui);
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, ROW), egui::Sense::click());
    let name = if row.group.is_empty() {
        row.label.clone()
    } else {
        format!("{}: {}", row.group, row.label)
    };
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, row.off.is_none(), selected, &name)
    });
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let (fill, ink, weak, mark) = if row.off.is_some() {
        let grey = tokens.text_weak.gamma_multiply(0.6);
        let fill = if selected {
            tokens.control
        } else {
            Color32::TRANSPARENT
        };
        (fill, grey, grey, tokens.text_weak)
    } else if selected {
        let soft = tokens.on_accent.gamma_multiply(0.8);
        (tokens.accent, tokens.on_accent, soft, tokens.on_accent)
    } else if response.hovered() {
        (
            tokens.control_hover,
            tokens.text,
            tokens.text_weak,
            tokens.accent,
        )
    } else {
        (
            Color32::TRANSPARENT,
            tokens.text,
            tokens.text_weak,
            tokens.accent,
        )
    };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 5.0, fill);
    let picture = egui::Rect::from_min_size(rect.min + vec2(6.0, 0.0), vec2(27.0, ROW));
    match row.sign {
        Some(Sign::Icon(icon)) => icons::paint(
            &painter,
            egui::Rect::from_center_size(picture.center(), vec2(16.0, 16.0)),
            ink,
            icon,
        ),
        Some(Sign::Face(face)) => tile_faces::paint_face(&painter, picture, face, ink),
        None => {}
    }
    let left = picture.right() + 9.0;
    let mut right = rect.right() - 10.0;
    let small = FontId::proportional(12.0);
    let detail = row.off.unwrap_or(&row.detail);
    if row.keys && row.off.is_none() {
        // The first two shortcuts, each a key cap.
        let mut caps: Vec<&str> = row.detail.split(", ").filter(|k| !k.is_empty()).collect();
        caps.truncate(2);
        for cap in caps.into_iter().rev() {
            let cap = style::paint_key_cap(&painter, cap, weak, |size| {
                egui::pos2(right - size.x, rect.center().y - size.y / 2.0)
            });
            right = cap.left() - 5.0;
        }
    } else if !detail.is_empty() {
        let mut job = LayoutJob::simple_singleline(detail.to_owned(), small, weak);
        job.wrap = egui::text::TextWrapping::truncate_at_width((right - left) * 0.55);
        let text = painter.layout_job(job);
        let at = egui::pos2(right - text.size().x, rect.center().y - text.size().y / 2.0);
        right = at.x;
        painter.galley(at, text, weak);
    }
    let plain = |color: Color32| TextFormat::simple(FontId::proportional(13.5), color);
    let bold = TextFormat::simple(FontId::new(13.5, FontFamily::Name(BOLD.into())), mark);
    let mut job = LayoutJob::default();
    if !row.group.is_empty() {
        job.append(&format!("{}: ", row.group), 0.0, plain(weak));
    }
    for (index, letter) in row.label.chars().enumerate() {
        let format = if row.marks.contains(&index) {
            bold.clone()
        } else {
            plain(ink)
        };
        job.append(letter.encode_utf8(&mut [0; 4]), 0.0, format);
    }
    job.wrap = egui::text::TextWrapping::truncate_at_width((right - left - 10.0).max(20.0));
    let text = painter.layout_job(job);
    let top = rect.center().y - text.size().y / 2.0;
    painter.galley(egui::pos2(left, top), text, ink);
    response
}
