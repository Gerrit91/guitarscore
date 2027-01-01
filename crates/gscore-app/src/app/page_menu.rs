//! The note, bar and track menus: in the score's right-click menu (after the edit
//! commands, before the panels) and in the menu bar. They act on the cursor (or the
//! selection); a right-click first moves the cursor to what was clicked, unless it is inside
//! the selection.

use gscore_edit::{ActionId, Command, Keymap, VoiceAction};
use gscore_model::{MeasureIndex, SystemBreak, TrackIndex};

use super::GuitarScoreApp;
use super::edit_effects::action_is_on;
use super::edit_palette::PaletteSnapshot;
use super::grid::GridAction;
use crate::state::{MeasureSelection, ViewState};

/// What was chosen in the menu, run after the page is drawn.
#[derive(Debug)]
pub(super) enum MenuChoice {
    /// An editor or palette action, as if its key was pressed.
    Action(ActionId),
    /// A sound change at the right-clicked beat.
    SoundSwitch {
        track: TrackIndex,
        measure: MeasureIndex,
        position: u16,
        sound: usize,
    },
    /// A point at the right-clicked beat that only sends MIDI messages.
    MidiPoint {
        track: TrackIndex,
        measure: MeasureIndex,
        position: u16,
    },
    /// A point already exists at the clicked position.
    EditAutomation(TrackIndex),
    /// A track or bar command, or a track window, like the track grid's menu (boxed: a
    /// grid action can carry a whole block).
    Grid(Box<GridAction>),
    /// The section editor on a bar: `fresh` starts a new section (no title or colour taken
    /// from the bar), otherwise it edits the one already there.
    Section { measure: MeasureIndex, fresh: bool },
    /// The selected bars as an image.
    SelectionImage,
    /// The transpose window, on the selection.
    Transpose,
    /// The views and layouts, at the section that starts at the bar.
    SectionLayout(MeasureIndex),
}

/// One of the menus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Section {
    /// The note (and beat) at the cursor.
    Note,
    /// The cursor's bar.
    Bar,
    /// The shown track.
    Track,
}

/// What the menu needs to know about the song at the cursor.
pub(super) struct MenuTarget<'a> {
    /// The palette's view of the cursor (or selection): its notes, beats and effects.
    pub(super) snapshot: &'a PaletteSnapshot,
    /// The shown track and how many there are.
    pub(super) track: usize,
    pub(super) tracks: usize,
    /// The cursor's bar and how many there are.
    pub(super) measure: usize,
    pub(super) measures: usize,
    /// Whether the song starts with a pickup bar.
    pub(super) pickup: bool,
    /// What the cursor's bar starts: a new page is ticked.
    pub(super) system_break: SystemBreak,
    /// Whether beats or bars are selected.
    pub(super) selected: bool,
    /// Where the section the cursor's bar is in starts.
    pub(super) section_start: Option<MeasureIndex>,
}

/// Opens the views and layouts at a section.
pub(super) const SECTION_LAYOUT: &str = "Layout of this section…";

/// Note techniques, toggled like their palette tiles.
const TECHNIQUES: &[ActionId] = &[
    ActionId::ToggleDeadNote,
    ActionId::ToggleGhostNote,
    ActionId::ToggleHammer,
    ActionId::TogglePalmMute,
    ActionId::ToggleLetRing,
    ActionId::ToggleStaccato,
    ActionId::ToggleAccent,
    ActionId::ToggleHeavyAccent,
    ActionId::ToggleVibrato,
    ActionId::ToggleWideVibrato,
    ActionId::ToggleTrill,
    ActionId::TrillOther,
    ActionId::ToggleTremoloPicking,
    ActionId::TremoloOther,
    ActionId::ToggleUpperMordent,
    ActionId::ToggleLowerMordent,
    ActionId::ToggleTurn,
    ActionId::ToggleInvertedTurn,
    ActionId::ChangeAccidental,
    ActionId::ToggleLeftHandTap,
    ActionId::ToggleStringNumber,
    ActionId::EditLeftFinger,
    ActionId::EditRightFinger,
];

const SLIDES: &[ActionId] = &[
    ActionId::ToggleShiftSlide,
    ActionId::ToggleLegatoSlide,
    ActionId::ToggleSlideInBelow,
    ActionId::ToggleSlideInAbove,
    ActionId::ToggleSlideOutDown,
    ActionId::ToggleSlideOutUp,
    ActionId::TogglePickSlideDown,
    ActionId::TogglePickSlideUp,
];

const HARMONICS: &[ActionId] = &[
    ActionId::ToggleNaturalHarmonic,
    ActionId::ToggleArtificialHarmonic,
    ActionId::ToggleTappedHarmonic,
    ActionId::TogglePinchHarmonic,
    ActionId::ToggleSemiHarmonic,
];

/// The content of one menu.
pub(super) fn section(
    ui: &mut egui::Ui,
    section: Section,
    target: &MenuTarget<'_>,
    keymap: &Keymap,
    choices: &mut Vec<MenuChoice>,
) {
    let mut menu = Menu {
        keymap,
        snapshot: target.snapshot,
        choices,
    };
    match section {
        Section::Note => menu.note(ui),
        Section::Bar => menu.bar(ui, target),
        Section::Track => menu.track(ui, target),
    }
}

/// Runs `show` with the menu target at the document's cursor. The snapshot is only taken
/// here, while a menu is open.
pub(super) fn with_target<R>(
    document: &crate::document::Document,
    shown: &[usize],
    show: impl FnOnce(&MenuTarget<'_>) -> R,
) -> R {
    let editor = document.editor();
    let at = editor.cursor();
    let snapshot = PaletteSnapshot::of_editor(editor);
    show(&MenuTarget {
        snapshot: &snapshot,
        track: at.track.get(),
        tracks: document.song().track_count(),
        measure: at.measure.get(),
        measures: document.song().measure_count(),
        pickup: document.song().pickup(),
        // With several tracks shown, the line breaks are the multitrack layout's.
        system_break: super::score_view::shown_break(document.song(), at.track, at.measure, shown),
        selected: editor.selection().is_some(),
        section_start: section_start(document.song(), at.measure),
    })
}

/// Where the section that `measure` is in starts, if one does by then.
pub(super) fn section_start(
    song: &gscore_model::Song,
    measure: MeasureIndex,
) -> Option<MeasureIndex> {
    (0..=measure.get())
        .rev()
        .map(MeasureIndex::new)
        .find(|at| song.section(*at).is_some())
}

impl GuitarScoreApp {
    /// Runs what was chosen in a menu, after drawing.
    pub(super) fn run_menu_choices(&mut self, choices: Vec<MenuChoice>, ctx: &egui::Context) {
        for choice in choices {
            match choice {
                MenuChoice::Action(action) => {
                    self.perform_action(gscore_edit::Action::Plain(action), ctx);
                }
                MenuChoice::SoundSwitch {
                    track,
                    measure,
                    position,
                    sound,
                } => self.apply_command(
                    Command::SetSoundSwitch {
                        track,
                        measure,
                        position,
                        sound,
                        value: None,
                    },
                    false,
                ),
                MenuChoice::MidiPoint {
                    track,
                    measure,
                    position,
                } => {
                    let command = Command::SetMidiPoint {
                        track,
                        measure,
                        position,
                        messages: Vec::new(),
                    };
                    self.apply_command(command, false);
                    // Its messages are entered there.
                    self.open_sound_automation(track.get());
                }
                MenuChoice::EditAutomation(track) => self.open_sound_automation(track.get()),
                MenuChoice::Grid(action) => self.apply_grid_action(*action),
                MenuChoice::Section { measure, fresh } => self.open_section_dialog(measure, fresh),
                MenuChoice::SelectionImage => {
                    self.ask_export(crate::export::ExportFormat::Selection, ctx);
                }
                MenuChoice::Transpose => self.open_transpose(),
                MenuChoice::SectionLayout(measure) => self.open_section_layout(measure),
            }
        }
    }
}

/// The score's right-click menu.
pub(super) fn show(
    ui: &mut egui::Ui,
    target: &MenuTarget<'_>,
    clicked: Option<(&gscore_model::Song, gscore_model::BeatPosition)>,
    keymap: &Keymap,
    view: &mut ViewState,
    choices: &mut Vec<MenuChoice>,
) {
    let mut menu = Menu {
        keymap,
        snapshot: target.snapshot,
        choices,
    };
    for action in [
        ActionId::Cut,
        ActionId::Copy,
        ActionId::Paste,
        ActionId::SelectAll,
    ] {
        menu.action(ui, action, None, true);
    }
    menu.selection_entries(ui, target);
    ui.separator();
    if let Some((song, beat)) = clicked {
        super::sound_automation::point_menu(ui, song, beat, keymap, menu.choices);
        ui.separator();
    }
    for (title, section) in [
        ("Note", Section::Note),
        ("Bar", Section::Bar),
        ("Track", Section::Track),
    ] {
        super::paged_menu::submenu(ui, title, |ui| match section {
            Section::Note => menu.note(ui),
            Section::Bar => menu.bar(ui, target),
            Section::Track => menu.track(ui, target),
        });
    }
    ui.separator();
    super::paged_menu::submenu(ui, "Panels", |ui| {
        ui.checkbox(&mut view.show_track_grid, "Track grid");
        ui.checkbox(&mut view.show_track_panel, "Track panel");
        ui.checkbox(&mut view.show_edit_panel, "Edit palette");
        ui.checkbox(&mut view.show_sync_strip, "Sync strip");
    });
}

/// The right-click menu of the name of the section that starts at `measure`.
pub(super) fn section_name(
    ui: &mut egui::Ui,
    measure: MeasureIndex,
    choices: &mut Vec<MenuChoice>,
) {
    let entries = [
        (
            "Edit section…",
            MenuChoice::Section {
                measure,
                fresh: false,
            },
        ),
        (SECTION_LAYOUT, MenuChoice::SectionLayout(measure)),
        (
            "Remove section",
            MenuChoice::Grid(Box::new(GridAction::Command {
                command: Command::ClearSection { measure },
                merge: false,
            })),
        ),
    ];
    for (label, choice) in entries {
        if ui.button(label).clicked() {
            choices.push(choice);
            ui.close();
        }
    }
}

/// The song grid's right-click menu. `bar` is the bar to cut or copy when none is selected;
/// `track`: with the entries about the track.
pub(super) fn grid_menu(
    ui: &mut egui::Ui,
    target: &MenuTarget<'_>,
    bar: Option<MeasureSelection>,
    track: bool,
    keymap: &Keymap,
    choices: &mut Vec<MenuChoice>,
) {
    let mut menu = Menu {
        keymap,
        snapshot: target.snapshot,
        choices,
    };
    for (action, one_bar) in [(ActionId::Cut, "Cut bar"), (ActionId::Copy, "Copy bar")] {
        // Without its keys: they cut or copy the cursor's beat when nothing is selected.
        match bar {
            Some(bar) => {
                if ui.button(one_bar).clicked() {
                    let select = GridAction::Select(bar);
                    menu.choices.push(MenuChoice::Grid(Box::new(select)));
                    menu.choices.push(MenuChoice::Action(action));
                    ui.close();
                }
            }
            None => menu.action(ui, action, None, true),
        }
    }
    menu.action(ui, ActionId::Paste, None, true);
    menu.action(ui, ActionId::PasteAround, None, true);
    menu.selection_entries(ui, target);
    ui.separator();
    super::paged_menu::submenu(ui, "Bar", |ui| menu.bar(ui, target));
    if track {
        super::paged_menu::submenu(ui, "Track", |ui| menu.track(ui, target));
    }
}

struct Menu<'a> {
    keymap: &'a Keymap,
    snapshot: &'a PaletteSnapshot,
    choices: &'a mut Vec<MenuChoice>,
}

impl Menu<'_> {
    /// An entry for `action` with its keys; checked when it is a technique that is on.
    fn action(&mut self, ui: &mut egui::Ui, action: ActionId, label: Option<&str>, enabled: bool) {
        let label = label.unwrap_or(action.label());
        let keys: Vec<String> = self
            .keymap
            .keys_for(action)
            .iter()
            .map(|chord| self.keymap.label(chord))
            .collect();
        let button = match action_is_on(action, self.snapshot) {
            Some(on) => egui::Button::selectable(on, label),
            None => egui::Button::new(label),
        }
        .shortcut_text(keys.join(", "));
        if ui.add_enabled(enabled, button).clicked() {
            self.choices.push(MenuChoice::Action(action));
            ui.close();
        }
    }

    /// An entry that runs a grid action.
    fn grid(&mut self, ui: &mut egui::Ui, label: &str, enabled: bool, action: GridAction) {
        let why = match label {
            "Delete track" => "A song has at least one track",
            "Move up" => "It is the first track",
            "Move down" => "It is the last track",
            _ => "",
        };
        let mut entry = ui.add_enabled(enabled, egui::Button::new(label));
        if !why.is_empty() {
            entry = entry.on_disabled_hover_text(why);
        }
        if entry.clicked() {
            self.choices.push(MenuChoice::Grid(Box::new(action)));
            ui.close();
        }
    }

    /// The selected bars transposed or saved as an image, while some are.
    fn selection_entries(&mut self, ui: &mut egui::Ui, target: &MenuTarget<'_>) {
        if target.selected && ui.button("Transpose…").clicked() {
            self.choices.push(MenuChoice::Transpose);
            ui.close();
        }
        if target.selected && ui.button("Save selected bars as image…").clicked() {
            self.choices.push(MenuChoice::SelectionImage);
            ui.close();
        }
    }

    /// An entry that opens the section editor on `measure` (`fresh`: a new section), with
    /// the key that does the same on the cursor's bar.
    fn section(
        &mut self,
        ui: &mut egui::Ui,
        label: &str,
        enabled: bool,
        measure: MeasureIndex,
        fresh: bool,
    ) {
        let key = super::toolbar::menu_shortcut(self.keymap, ActionId::EditSection);
        if ui
            .add_enabled(enabled, egui::Button::new(label).shortcut_text(key))
            .clicked()
        {
            self.choices.push(MenuChoice::Section { measure, fresh });
            ui.close();
        }
    }

    /// A ticked (`on`) or plain entry that runs `command`.
    fn toggle(
        &mut self,
        ui: &mut egui::Ui,
        label: &str,
        on: bool,
        enabled: bool,
        command: Command,
    ) {
        if ui
            .add_enabled(enabled, egui::Button::selectable(on, label))
            .clicked()
        {
            self.choices
                .push(MenuChoice::Grid(Box::new(GridAction::Command {
                    command,
                    merge: false,
                })));
            ui.close();
        }
    }

    fn note(&mut self, ui: &mut egui::Ui) {
        let notes = !self.snapshot.note_targets.is_empty();
        let beats = !self.snapshot.beats.is_empty();
        self.action(ui, ActionId::ToggleBend, Some("Bend…"), notes);
        self.action(ui, ActionId::ToggleWhammy, Some("Whammy bar…"), beats);
        self.action(ui, ActionId::GraceNote, Some("Grace note…"), notes);
        super::paged_menu::submenu(ui, "Techniques", |ui| {
            for &action in TECHNIQUES {
                self.action(ui, action, None, notes);
            }
        });
        super::paged_menu::submenu(ui, "Slides", |ui| {
            for &action in SLIDES {
                self.action(ui, action, None, notes);
            }
        });
        super::paged_menu::submenu(ui, "Harmonics", |ui| {
            for &action in HARMONICS {
                self.action(ui, action, None, notes);
            }
        });
        ui.separator();
        self.action(ui, ActionId::ToggleTie, None, notes);
        self.action(ui, ActionId::TieBeat, Some("Tie beat"), beats);
        for action in [
            ActionId::NoteToHigherString,
            ActionId::NoteToLowerString,
            ActionId::FretToHigherString,
            ActionId::FretToLowerString,
        ] {
            let step = action.string_step();
            let movable = step.is_some_and(|step| self.snapshot.string_move(step).1.is_none());
            self.action(ui, action, None, movable);
        }
        self.voices(ui, notes);
        self.action(ui, ActionId::EditBeatText, Some("Beat text…"), beats);
        self.action(ui, ActionId::MakeRest, Some("Make rest"), beats);
        self.action(ui, ActionId::ClearNote, Some("Delete note"), notes);
        ui.separator();
        self.action(ui, ActionId::DurationShorter, None, beats);
        self.action(ui, ActionId::DurationLonger, None, beats);
        self.action(ui, ActionId::InsertBeat, None, true);
        self.action(ui, ActionId::DeleteBeat, None, beats);
    }

    /// Notes to another voice, the bar's voices swapped, and every voice open to edits.
    fn voices(&mut self, ui: &mut egui::Ui, notes: bool) {
        let own = self.snapshot.cursor.voice;
        super::paged_menu::submenu(ui, "Voices", |ui| {
            let cursors = (own.get() > 0).then_some(Some(own));
            for voice in cursors.into_iter().chain([None]) {
                let clear = super::edit_palette::clear_voice_entry(ui, self.snapshot, voice);
                let clear = clear.map(|command| GridAction::Command {
                    command,
                    merge: false,
                });
                self.choices
                    .extend(clear.map(|clear| MenuChoice::Grid(Box::new(clear))));
            }
            ui.separator();
            for info in gscore_edit::ACTIONS {
                let enabled = match info.action.voice_action() {
                    Some(VoiceAction::Move(to)) => notes && to != own,
                    Some(VoiceAction::Swap(to)) => self.snapshot.swap_problem(to).is_none(),
                    Some(_) => true,
                    None => continue,
                };
                self.action(ui, info.action, None, enabled);
                if matches!(
                    info.action,
                    ActionId::VoiceFour | ActionId::MoveToVoiceFour | ActionId::SwapWithVoiceFour
                ) {
                    ui.separator();
                }
            }
        });
    }

    fn bar(&mut self, ui: &mut egui::Ui, target: &MenuTarget<'_>) {
        self.action(ui, ActionId::InsertMeasure, Some("Insert bar before"), true);
        self.grid(
            ui,
            "Insert bar after",
            true,
            GridAction::Command {
                command: Command::InsertMeasure {
                    measure: MeasureIndex::new(target.measure.saturating_add(1)),
                },
                merge: false,
            },
        );
        self.action(
            ui,
            ActionId::DeleteMeasure,
            Some("Delete bar"),
            target.measures > 1,
        );
        ui.separator();
        // A bar starts a new page; clicking it when ticked removes the break.
        let on = target.system_break == SystemBreak::Page;
        self.toggle(
            ui,
            "Page break before this bar",
            on,
            target.measure > 0,
            Command::SetSystemBreak {
                track: TrackIndex::new(target.track),
                measure: MeasureIndex::new(target.measure),
                kind: if on {
                    SystemBreak::None
                } else {
                    SystemBreak::Page
                },
            },
        );
        self.toggle(
            ui,
            "First bar is a pickup (upbeat)",
            target.pickup,
            target.measures > 0,
            Command::SetPickup {
                pickup: !target.pickup,
            },
        );
        ui.separator();
        // The section marker of the bar: its title and colour are edited in the staff
        // dialog, so a new or edited one is one undo step, as from the palette.
        let measure = MeasureIndex::new(target.measure);
        let bar_exists = target.measure < target.measures;
        let has_section = target.snapshot.section.is_some();
        self.section(
            ui,
            "New section…",
            bar_exists && !has_section,
            measure,
            true,
        );
        self.section(
            ui,
            "Edit section…",
            bar_exists && has_section,
            measure,
            false,
        );
        let layout = egui::Button::new(SECTION_LAYOUT);
        let entry = ui.add_enabled(target.section_start.is_some(), layout);
        if entry.clicked()
            && let Some(at) = target.section_start
        {
            self.choices.push(MenuChoice::SectionLayout(at));
            ui.close();
        }
        self.grid(
            ui,
            "Remove section",
            bar_exists && has_section,
            GridAction::Command {
                command: Command::ClearSection { measure },
                merge: false,
            },
        );
        ui.separator();
        self.grid(
            ui,
            "Select bar",
            true,
            GridAction::Select(MeasureSelection::new(target.measure)),
        );
    }

    fn track(&mut self, ui: &mut egui::Ui, target: &MenuTarget<'_>) {
        let track = target.track;
        let index = TrackIndex::new(track);
        self.grid(
            ui,
            "Track properties…",
            true,
            GridAction::TrackProperties { track },
        );
        ui.separator();
        self.grid(
            ui,
            "Add track above…",
            true,
            GridAction::NewTrack { at: track },
        );
        self.grid(
            ui,
            "Add track below…",
            true,
            GridAction::NewTrack {
                at: track.saturating_add(1),
            },
        );
        self.grid(
            ui,
            "Layout of this track…",
            true,
            GridAction::TrackLayout { track },
        );
        self.action(ui, ActionId::ResetDesign, None, true);
        ui.separator();
        self.grid(
            ui,
            "Duplicate track",
            true,
            GridAction::CommandShowing {
                command: Command::DuplicateTrack { track: index },
                track: track.saturating_add(1),
            },
        );
        ui.separator();
        self.grid(
            ui,
            "Move up",
            track > 0,
            GridAction::CommandShowing {
                command: Command::MoveTrack {
                    from: index,
                    to: TrackIndex::new(track.saturating_sub(1)),
                },
                track: track.saturating_sub(1),
            },
        );
        self.grid(
            ui,
            "Move down",
            track.saturating_add(1) < target.tracks,
            GridAction::CommandShowing {
                command: Command::MoveTrack {
                    from: index,
                    to: TrackIndex::new(track.saturating_add(1)),
                },
                track: track.saturating_add(1),
            },
        );
        ui.separator();
        self.grid(
            ui,
            "Delete track",
            target.tracks > 1,
            GridAction::Command {
                command: Command::DeleteTrack { track: index },
                merge: false,
            },
        );
    }
}
