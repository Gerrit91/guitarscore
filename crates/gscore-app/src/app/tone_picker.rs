//! The sound picker the track panel and the Sound chain window share: a small, filterable
//! table of General MIDI programs (or drum kits) for the MIDI synth, or of our tones for
//! physically modelled strings. Rows are grouped by family, the track's current choice is
//! highlighted and scrolled into view, and a hover shows what a tone is.

// Wired into the track panel and the Sound chain window by the following steps; until
// then the table is exercised by its tests only.
#![allow(dead_code)]

use egui::{Align, Align2, FontId, Rect, RichText, Sense, Stroke, pos2, vec2};

use super::style;
use crate::settings::ChainPreset;
use crate::tone_library::{self, ToneFamily};
use gscore_sound_state::drum_preset::{DRUMS_KIND, DrumPreset};

/// What a row chooses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum PickerChoice {
    /// A General MIDI program (0-127) for the internal synth or a hardware one.
    Program(u8),
    /// A drum kit: its program in the SoundFont's percussion bank.
    DrumKit(u8),
    /// One of our built-in tones (a drum track's: one of our drum presets), by name.
    BuiltIn(String),
    /// One of the user's saved tones: its kind id ([`DRUMS_KIND`] for a drum preset) and
    /// its name.
    Saved { kind: String, name: String },
}

impl PickerChoice {
    /// Instrument shown for a MIDI row, in the bank this choice belongs to.
    pub(super) fn symbol(&self) -> Option<gscore_model::InstrumentSymbol> {
        super::instruments::program_symbol(
            choice_program(self)?,
            matches!(self, Self::DrumKit(_)),
            0,
        )
    }

    /// A stable id, for scrolling the current choice into view.
    pub(super) fn id(&self) -> String {
        match self {
            PickerChoice::Program(program) => format!("program:{program}"),
            PickerChoice::DrumKit(program) => format!("kit:{program}"),
            PickerChoice::BuiltIn(name) => format!("tone:{name}"),
            PickerChoice::Saved { kind, name } => format!("saved:{kind}:{name}"),
        }
    }
}

/// One line of the table, with the group header that introduces it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct PickerRow {
    /// The family header shown above this row, if this is the first row of a group.
    pub group: Option<&'static str>,
    pub choice: PickerChoice,
    pub label: String,
    /// More about the row, shown on hover and searched by the filter.
    pub hint: String,
    /// The track's current choice.
    pub selected: bool,
    /// The tone its preset starts on (a built-in tone), marked in the list.
    pub default: bool,
}

/// What the picker keeps between frames: the filter text and the row to reveal next.
#[derive(Debug, Default)]
pub(super) struct TonePickerState {
    filter: String,
    /// Whether the filter field is open over the table.
    filter_open: bool,
    /// The field should take the keyboard on this frame (just opened).
    filter_focus: bool,
    /// The groups folded shut. A filter shows its matches in every group regardless.
    closed_groups: std::collections::BTreeSet<&'static str>,
    /// The row to scroll into view on the next frame.
    reveal: Option<String>,
    /// The choice the last frame highlighted, so a new one is revealed once.
    seen: Option<String>,
    /// A saved tone waiting for the delete confirmation: its kind and name.
    pending_delete: Option<(String, String)>,
}

/// What the picker asked for this frame.
#[derive(Debug, Default)]
pub(super) struct PickerAnswer {
    /// The row clicked.
    pub choice: Option<PickerChoice>,
    /// A saved tone the user confirmed deleting: its kind and name.
    pub delete: Option<(String, String)>,
}

impl TonePickerState {
    /// Shows nothing but the table's rows (for a fresh picker).
    pub(super) fn new() -> Self {
        TonePickerState::default()
    }
}

/// Whether a row matches `filter` (its name, its family or its hint; empty matches all).
fn matches(row: &PickerRow, filter: &str) -> bool {
    let filter = filter.trim().to_lowercase();
    if filter.is_empty() {
        return true;
    }
    row.label.to_lowercase().contains(&filter)
        || row.hint.to_lowercase().contains(&filter)
        || row
            .group
            .is_some_and(|group| group.to_lowercase().contains(&filter))
}

/// Shows the picker and returns the row clicked this frame, with the usual eight rows.
/// `what` names the table ("tone presets", "programs") for its filter's labels.
pub(super) fn picker(
    ui: &mut egui::Ui,
    id_salt: &str,
    what: &str,
    rows: &[PickerRow],
    state: &mut TonePickerState,
) -> PickerAnswer {
    picker_rows(
        ui,
        id_salt,
        what,
        rows,
        state,
        super::table::VISIBLE_ROWS,
        None,
    )
}

/// Shows the picker with `visible` rows at once and returns what it asked for this frame.
/// `reveal` asks for a row to be scrolled into view even when it is not the current choice
/// (the saved tone being worked on, which may have moved since it was saved).
pub(super) fn picker_rows(
    ui: &mut egui::Ui,
    id_salt: &str,
    what: &str,
    rows: &[PickerRow],
    state: &mut TonePickerState,
    visible: usize,
    reveal: Option<&PickerChoice>,
) -> PickerAnswer {
    // A new current choice is scrolled into view once, as is the first frame's; a tone
    // being worked on is revealed even when its knobs moved away from it.
    let selected = reveal.map(PickerChoice::id).or_else(|| {
        rows.iter()
            .find(|row| row.selected)
            .map(|row| row.choice.id())
    });
    if state.seen != selected {
        state.reveal.clone_from(&selected);
        state.seen = selected;
    }
    let tokens = style::tokens(ui);
    let row_height = super::table::row_height(ui);
    // The filter is a corner icon over the table, not a row of its own.
    let top = ui.cursor().min;
    let filter_rect = Rect::from_min_size(
        pos2(ui.max_rect().right() - 26.0, top.y + 1.0),
        vec2(24.0, 24.0),
    );
    let mut answer = PickerAnswer::default();
    // One dark surface behind the whole table, not a dark box per row with the panel
    // showing through the gaps.
    super::table::surface(ui, id_salt, visible, |ui| {
        let width = ui.available_width();
        let filtering = !state.filter.trim().is_empty();
        let shown: Vec<&PickerRow> = rows
            .iter()
            .filter(|row| matches(row, &state.filter))
            .collect();
        if shown.is_empty() {
            ui.label(RichText::new("Nothing matches the filter").weak());
            return;
        }
        let mut index = 0;
        while index < shown.len() {
            let Some(first) = shown.get(index) else {
                break;
            };
            let group = first.group;
            let end = group.map_or(index.saturating_add(1), |group| {
                shown
                    .get(index..)
                    .unwrap_or_default()
                    .iter()
                    .position(|row| row.group != Some(group))
                    .map_or(shown.len(), |offset| index.saturating_add(offset))
            });
            if let Some(group) = group {
                let open = filtering || !state.closed_groups.contains(group);
                if group_header(ui, group, open, width, row_height, tokens) && !filtering {
                    if open {
                        state.closed_groups.insert(group);
                    } else {
                        state.closed_groups.remove(group);
                    }
                }
                if open {
                    for row in shown.get(index..end).unwrap_or_default() {
                        if table_row(ui, row, state.reveal.as_deref(), &mut state.pending_delete) {
                            answer.choice = Some(row.choice.clone());
                        }
                    }
                }
            } else if let Some(row) = shown.get(index)
                && table_row(ui, row, state.reveal.as_deref(), &mut state.pending_delete)
            {
                answer.choice = Some(row.choice.clone());
            }
            index = end.max(index.saturating_add(1));
        }
    });
    state.reveal = None;
    // The funnel sits over the table's top-right corner and opens the filter field.
    let filter = ui.interact(
        filter_rect,
        ui.scope_id().with((id_salt, "tone_filter")),
        Sense::click(),
    );
    ui.ctx().accesskit_node_builder(filter.id, |node| {
        node.set_role(egui::Role::Button);
        node.set_label(format!("Filter the {what}"));
    });
    let filter_on = !state.filter.is_empty();
    if filter.hovered() || filter_on {
        ui.painter().rect_filled(
            filter_rect,
            3.0,
            if filter_on {
                tokens.accent.gamma_multiply(0.45)
            } else {
                tokens.control_hover
            },
        );
    }
    super::icons::paint(
        ui.painter(),
        filter_rect.shrink(2.0),
        tokens.text_weak,
        super::icons::Icon::Filter,
    );
    let filter = filter.on_hover_text(format!("Filter the {what} by name or family"));
    if filter.clicked() {
        state.filter_open = !state.filter_open;
        state.filter_focus = state.filter_open;
    }
    if state.filter_open {
        // A field right beside the magnifier, over the table: it has no row of its own and
        // does not hold up clicks on the rows around it. Its right edge is placed, so it
        // stays next to the icon however wide it is (with or without its clear button).
        let at = pos2(filter_rect.left() - 2.0, filter_rect.center().y);
        egui::Area::new(ui.scope_id().with((id_salt, "tone_filter_field")))
            .order(egui::Order::Foreground)
            .pivot(Align2::RIGHT_CENTER)
            .fixed_pos(at)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style())
                    .inner_margin(4)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let edit = ui.add(
                                egui::TextEdit::singleline(&mut state.filter)
                                    .hint_text("Filter")
                                    .desired_width(160.0),
                            );
                            ui.ctx().accesskit_node_builder(edit.id, |node| {
                                node.set_label(format!("Filter {what}"))
                            });
                            if state.filter_focus {
                                edit.request_focus();
                                state.filter_focus = false;
                            }
                            if !state.filter.is_empty() && ui.small_button("×").clicked() {
                                state.filter.clear();
                            }
                        });
                    });
            });
        if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
            state.filter_open = false;
        }
    }
    // A saved tone's menu asked to delete it: confirm first, then say so.
    if let Some((kind, name)) = state.pending_delete.clone() {
        let reply = super::alert::alert(
            ui.ctx(),
            "Delete tone",
            super::alert::AlertIcon::Warning,
            &format!("Delete the saved tone \"{name}\"?"),
            |ui| {
                ui.label(
                    "It goes from the tone lists for every track. A track playing it keeps \
                     its knobs as they are now.",
                );
            },
            &[
                super::alert::Answer {
                    text: "Delete",
                    main: true,
                },
                super::alert::Answer {
                    text: "Cancel",
                    main: false,
                },
            ],
        );
        match reply {
            super::alert::Reply::Answer(0) => {
                answer.delete = Some((kind, name));
                state.pending_delete = None;
            }
            super::alert::Reply::Answer(_) | super::alert::Reply::Closed => {
                state.pending_delete = None;
            }
            super::alert::Reply::Open => {}
        }
    }
    answer
}

/// A group's header: a disclosure triangle and its name. Folded groups show only this.
/// True when clicked.
pub(super) fn group_header(
    ui: &mut egui::Ui,
    group: &str,
    open: bool,
    width: f32,
    row_height: f32,
    tokens: &style::Tokens,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(width, row_height), Sense::click());
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_role(egui::Role::Button);
        node.set_label(format!("Group: {group}"));
    });
    if response.hovered() {
        ui.painter().rect_filled(rect, 3.0, tokens.control_hover);
    }
    let center = pos2(rect.left() + 9.0, rect.center().y);
    let points = if open {
        vec![
            center + vec2(-3.0, -1.5),
            center + vec2(3.0, -1.5),
            center + vec2(0.0, 2.5),
        ]
    } else {
        vec![
            center + vec2(-1.5, -3.0),
            center + vec2(-1.5, 3.0),
            center + vec2(2.5, 0.0),
        ]
    };
    ui.painter().add(egui::Shape::convex_polygon(
        points,
        tokens.text_weak,
        Stroke::NONE,
    ));
    ui.painter()
        .with_clip_rect(rect.shrink2(vec2(18.0, 0.0)))
        .text(
            pos2(rect.left() + 18.0, rect.center().y),
            Align2::LEFT_CENTER,
            group,
            FontId::proportional(12.0),
            tokens.text_weak,
        );
    // A soft line under the header, like the ones between the items.
    let line = rect.bottom() - 0.5;
    ui.painter().line_segment(
        [
            pos2(rect.left() + 4.0, line),
            pos2(rect.right() - 4.0, line),
        ],
        Stroke::new(1.0, tokens.line.gamma_multiply(0.65)),
    );
    response
        .on_hover_text(if open {
            "Fold this group shut"
        } else {
            "Open this group"
        })
        .clicked()
}

/// One row of the table: the shared row of [`super::table`], revealed when it is the one
/// a change asks for. True when clicked.
fn table_row(
    ui: &mut egui::Ui,
    row: &PickerRow,
    reveal: Option<&str>,
    pending_delete: &mut Option<(String, String)>,
) -> bool {
    let label = if row.default {
        format!("{}  ·  default", row.label)
    } else {
        row.label.clone()
    };
    let saved = matches!(row.choice, PickerChoice::Saved { .. });
    let loudspeaker = super::tone_hover::spot_width(ui.ctx());
    let (rect, response) = super::table::row(
        ui,
        &super::table::Row {
            label: &label,
            detail: None,
            swatch: None,
            symbol: row.choice.symbol(),
            selected: row.selected,
            draggable: false,
            accessible: &label,
            hint: &row.hint,
            reserve_right: loudspeaker + if saved { 24.0 } else { 0.0 },
            check: None,
        },
    );
    if reveal == Some(row.choice.id().as_str()) {
        ui.scroll_to_rect(rect, Some(Align::Center));
    }
    super::tone_hover::spot(ui, &response, &row.choice, None);
    // A saved tone has its trash can at the row's right, before the loudspeaker; a click asks first. (A
    // right-click anywhere on the row offers the same.)
    if let PickerChoice::Saved { kind, name } = &row.choice {
        let trash = Rect::from_center_size(
            pos2(rect.right() - loudspeaker - 12.0, rect.center().y),
            vec2(22.0, rect.height().max(18.0)),
        );
        let button = ui.interact(
            trash,
            ui.scope_id().with(("delete_saved_tone", row.choice.id())),
            Sense::click(),
        );
        ui.ctx().accesskit_node_builder(button.id, |node| {
            node.set_role(egui::Role::Button);
            node.set_label(format!("Delete saved tone {name}"));
        });
        let tokens = style::tokens(ui);
        let visuals = ui.style().interact(&button);
        if button.hovered() || button.has_focus() {
            ui.painter().rect_filled(trash, 3.0, visuals.weak_bg_fill);
        }
        super::icons::paint(
            ui.painter(),
            trash.shrink(2.5),
            if button.hovered() || button.has_focus() {
                tokens.text
            } else {
                tokens.text_weak
            },
            super::icons::Icon::Delete,
        );
        if button.clicked() {
            *pending_delete = Some((kind.clone(), name.clone()));
        }
    }
    if let PickerChoice::Saved { kind, name } = &row.choice {
        egui::Popup::context_menu(&response).show(|ui| {
            if ui.button(format!("Delete \"{name}\"…")).clicked() {
                *pending_delete = Some((kind.clone(), name.clone()));
                ui.close();
            }
        });
    }
    response.clicked()
}

/// The standard General MIDI families and the programs they span.
const FAMILIES: [(&str, u8, u8); 16] = [
    ("Piano", 0, 7),
    ("Chromatic percussion", 8, 15),
    ("Organ", 16, 23),
    ("Guitar", 24, 31),
    ("Bass", 32, 39),
    ("Strings", 40, 47),
    ("Ensemble", 48, 55),
    ("Brass", 56, 63),
    ("Reed", 64, 71),
    ("Pipe", 72, 79),
    ("Synth lead", 80, 87),
    ("Synth pad", 88, 95),
    ("Synth effects", 96, 103),
    ("Ethnic", 104, 111),
    ("Percussive", 112, 119),
    ("Sound effects", 120, 127),
];

/// The name a track's tone shows under: the built-in or saved tone it is, else the one it
/// was dialed in from with "(changed)", else "Unsaved tone".
pub(super) fn tone_display_name(current: Option<&PickerChoice>, basis: Option<&str>) -> String {
    match (current, basis) {
        (Some(PickerChoice::BuiltIn(name) | PickerChoice::Saved { name, .. }), _) => name.clone(),
        (Some(PickerChoice::DrumKit(program)), _) => drum_kit_name(*program).to_owned(),
        (_, Some(name)) => format!("{name} (changed)"),
        _ => "Unsaved tone".to_owned(),
    }
}

/// The built-in or saved tone that exactly matches `tone`, if one does. Several tones can
/// have the same settings (every program has a tone of its own, and many built-in tones
/// were imported from saved ones); then `chosen` (the row last clicked for the track) is
/// the one while it still matches, else the built-in tone named `prefer` (the track's
/// default), else the first built-in, else the first saved one.
pub(super) fn current_tone_choice(
    tone: &crate::chain_settings::Tone,
    chosen: Option<&PickerChoice>,
    prefer: Option<&str>,
    saved: &[ChainPreset],
) -> Option<PickerChoice> {
    current_tone_choice_of(tone, chosen, prefer, saved, tone_library::all())
}

/// The tone a saved one plays: a knob it was saved without (an older settings file) is its
/// kind's, as playback fills it in.
pub(super) fn saved_tone(preset: &ChainPreset) -> Option<crate::chain_settings::Tone> {
    let kind = crate::settings::kind_from_id(&preset.kind)?;
    Some(crate::chain_settings::Tone {
        kind,
        sound: preset.sound.for_kind(kind),
        chain: preset.chain.clone(),
    })
}

/// [`current_tone_choice`] with `built_in` as the built-in library.
fn current_tone_choice_of(
    tone: &crate::chain_settings::Tone,
    chosen: Option<&PickerChoice>,
    prefer: Option<&str>,
    saved: &[ChainPreset],
    built_in: &[tone_library::BuiltInTone],
) -> Option<PickerChoice> {
    let is_saved = |preset: &&ChainPreset| saved_tone(preset).as_ref() == Some(tone);
    let still_chosen = match chosen {
        Some(PickerChoice::BuiltIn(name)) => built_in
            .iter()
            .any(|built| built.name == *name && built.tone == *tone),
        Some(PickerChoice::Saved { kind, name }) => saved
            .iter()
            .filter(|preset| preset.kind == *kind && preset.name == *name)
            .any(|preset| is_saved(&preset)),
        _ => false,
    };
    if still_chosen {
        return chosen.cloned();
    }
    let mut matching = built_in.iter().filter(|built| built.tone == *tone);
    let first = matching.clone().next();
    if let Some(built_in) = matching
        .find(|built| Some(built.name.as_str()) == prefer)
        .or(first)
    {
        return Some(PickerChoice::BuiltIn(built_in.name.clone()));
    }
    saved
        .iter()
        .find(is_saved)
        .map(|preset| PickerChoice::Saved {
            kind: preset.kind.clone(),
            name: preset.name.clone(),
        })
}

/// What the source switch chooses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SoundSource {
    Engine(gscore_play::TrackEngine),
    /// A drum track's recorded kits.
    Samples,
}

/// One source of [`source_switch`]: its short name, its full one, its tooltip (when it cannot
/// be chosen, why) and whether it can.
type SourceItem = (&'static str, &'static str, &'static str, bool);

/// The sources `player` has (MIDI synth, PM synthesis - for a drum track the recorded kits -, a
/// hardware synthesizer or a plugin) and which one plays.
fn sources(player: &super::track_engine::TrackPlayer) -> (Vec<SourceItem>, usize) {
    use gscore_play::TrackEngine;
    const MIDI_TIP: &str = "The internal synth plays the track with the SoundFont (General MIDI)";
    const PM_TIP: &str =
        "Physical modelling: the strings are synthesized and played through the chain";
    const PM_DISABLED_TIP: &str = "Physical modelling: the strings are synthesized and played \
         through the chain\nOnly guitars and basses can be played by modelled strings";
    const SAMPLES_TIP: &str =
        "A recorded drum kit plays the track, every part through its own chain";
    const PLUGIN_TIP: &str =
        "A plugin instrument (CLAP or VST3) plays the track, through its chain";
    const MIDI_OUT_TIP: &str = "A hardware synthesizer on a MIDI output port plays the track; its sound does not come \
         back through the mixer";
    // The short names are visible; the accessible names say what each source is.
    // The browser has no MIDI ports: no MIDI out there.
    let midi_out =
        cfg!(not(target_arch = "wasm32")).then_some(("MIDI out", "MIDI out", MIDI_OUT_TIP, true));
    // Nor plugins.
    let plugin = cfg!(not(target_arch = "wasm32")).then_some((
        "Plugin",
        "Plugin instrument",
        PLUGIN_TIP,
        true,
    ));
    let second = if player.drums {
        ("Samples", "Recorded drum kits", SAMPLES_TIP, true)
    } else if player.strings {
        ("PM", "PM Synthesis", PM_TIP, true)
    } else {
        ("PM", "PM Synthesis", PM_DISABLED_TIP, false)
    };
    let items: Vec<_> = [("MIDI", "MIDI synth", MIDI_TIP, true), second]
        .into_iter()
        .chain(midi_out)
        .chain(plugin)
        .collect();
    let chosen = match player.engine {
        TrackEngine::SoundFont => usize::from(player.kit.is_some()),
        TrackEngine::Modelled(_) => 1,
        #[cfg(not(target_arch = "wasm32"))]
        TrackEngine::MidiOut => 2,
        #[cfg(not(target_arch = "wasm32"))]
        TrackEngine::Plugin => 3,
        #[cfg(target_arch = "wasm32")]
        TrackEngine::MidiOut | TrackEngine::Plugin => 0,
    };
    (items, chosen)
}

/// The sound source switch the track panel and the Sound chain window share. Returns the
/// source clicked.
pub(super) fn source_switch(
    ui: &mut egui::Ui,
    player: &super::track_engine::TrackPlayer,
) -> Option<SoundSource> {
    let (items, chosen) = sources(player);
    // "Samples" is longer than "PM", and the track panel's row has an icon after the switch.
    let clicked = if player.drums {
        super::tiles::segments_with_tips_tight(ui, &items, chosen)
    } else {
        super::tiles::segments_with_tips_enabled(ui, &items, chosen)
    }?;
    Some(source_at(player, clicked))
}

/// [`source_switch`] in the practice view's look.
pub(super) fn practice_source_switch(
    ui: &mut egui::Ui,
    player: &super::track_engine::TrackPlayer,
) -> Option<SoundSource> {
    let (items, chosen) = sources(player);
    let choices: Vec<_> = items
        .iter()
        .enumerate()
        .map(
            |(at, &(label, name, tip, possible))| super::practice::Segment {
                name,
                tip,
                why_not: (!possible).then_some(tip),
                ..super::practice::Segment::new(label, at == chosen)
            },
        )
        .collect();
    let clicked = super::practice::segment_row(ui, &choices)?;
    Some(source_at(player, clicked))
}

/// The source at `place` of [`sources`].
fn source_at(player: &super::track_engine::TrackPlayer, place: usize) -> SoundSource {
    use gscore_play::TrackEngine;
    match place {
        0 => SoundSource::Engine(TrackEngine::SoundFont),
        1 if player.drums => SoundSource::Samples,
        // The track's own kind of string, or the one its preset stands for.
        1 => SoundSource::Engine(match player.engine {
            TrackEngine::Modelled(kind) => TrackEngine::Modelled(kind),
            _ => {
                TrackEngine::Modelled(player.preset_kind.unwrap_or(gscore_play::StringKind::Steel))
            }
        }),
        2 => SoundSource::Engine(TrackEngine::MidiOut),
        _ => SoundSource::Engine(TrackEngine::Plugin),
    }
}

/// The General MIDI programs (or, for a drum track, the percussion bank's kits), grouped by
/// family, with `program` highlighted.
pub(super) fn general_midi_rows(program: u8, drums: bool) -> Vec<PickerRow> {
    if drums {
        return drum_kit_rows(program);
    }
    let mut rows = Vec::new();
    for (family, first, last) in FAMILIES {
        for candidate in first..=last {
            rows.push(PickerRow {
                group: Some(family),
                choice: PickerChoice::Program(candidate),
                label: format!("{candidate}: {}", gscore_model::program_name(candidate)),
                hint: format!(
                    "General MIDI program {candidate}, {}",
                    family.to_lowercase()
                ),
                selected: candidate == program,
                default: false,
            });
        }
    }
    rows
}

/// What `player`'s track can be played with besides modelled strings: the General MIDI
/// programs, or a drum track's presets ([`drum_rows`]).
pub(super) fn program_rows(
    player: &super::track_engine::TrackPlayer,
    current: Option<&PickerChoice>,
    saved: &[DrumPreset],
) -> Vec<PickerRow> {
    // A hardware synthesizer has its own drums, without a mix of ours.
    if player.drums && player.engine == gscore_play::TrackEngine::SoundFont {
        drum_rows(player, current, saved)
    } else {
        general_midi_rows(player.program, player.drums)
    }
}

/// A drum track's presets for what plays it: the recorded kits' built-in ones under each
/// kit, or the SoundFont's General MIDI kits; the user's own for the same source first.
fn drum_rows(
    player: &super::track_engine::TrackPlayer,
    current: Option<&PickerChoice>,
    saved: &[DrumPreset],
) -> Vec<PickerRow> {
    let samples = player.kit.is_some();
    let of_saved = |preset: &DrumPreset| {
        let choice = PickerChoice::Saved {
            kind: DRUMS_KIND.to_owned(),
            name: preset.name.clone(),
        };
        PickerRow {
            group: Some("Saved"),
            label: preset.name.clone(),
            hint: preset.recorded().map_or_else(
                || format!("Your mix of the {} kit", drum_kit_name(preset.program)),
                |kit| format!("Your mix of {}", kit.name()),
            ),
            selected: current == Some(&choice),
            choice,
            default: false,
        }
    };
    let own = saved
        .iter()
        .filter(|preset| preset.recorded().is_some() == samples)
        .map(of_saved);
    if !samples {
        let saved_plays = matches!(current, Some(PickerChoice::Saved { .. }));
        let kits = drum_kit_rows(player.program).into_iter();
        return own
            .chain(kits.map(|row| PickerRow {
                selected: row.selected && !saved_plays,
                ..row
            }))
            .collect();
    }
    let default = gscore_play::RecordedKit::for_program(player.program)
        .and_then(DrumPreset::default_of)
        .map(|preset| preset.name.as_str());
    let built_in = DrumPreset::built_in().iter().filter_map(|preset| {
        let choice = PickerChoice::BuiltIn(preset.name.clone());
        Some(PickerRow {
            group: Some(preset.recorded()?.title()),
            label: preset.name.clone(),
            hint: preset.description.clone(),
            selected: current == Some(&choice),
            choice,
            default: default == Some(preset.name.as_str()),
        })
    });
    own.chain(built_in).collect()
}

/// The drum preset `mix` is, if one is just that: `chosen` (the row last clicked) while it
/// still is, else a built-in one, else a saved one.
pub(super) fn current_drum_choice(
    mix: &DrumPreset,
    chosen: Option<&PickerChoice>,
    saved: &[DrumPreset],
) -> Option<PickerChoice> {
    if let Some(chosen) = chosen
        && drum_preset_of(chosen, saved).is_some_and(|preset| preset.same_mix(mix))
    {
        return Some(chosen.clone());
    }
    let built_in = DrumPreset::built_in()
        .iter()
        .find(|preset| preset.same_mix(mix));
    if let Some(preset) = built_in {
        return Some(PickerChoice::BuiltIn(preset.name.clone()));
    }
    let own = saved.iter().find(|preset| preset.same_mix(mix))?;
    Some(PickerChoice::Saved {
        kind: DRUMS_KIND.to_owned(),
        name: own.name.clone(),
    })
}

/// The drum preset a row chooses.
pub(super) fn drum_preset_of<'a>(
    choice: &PickerChoice,
    saved: &'a [DrumPreset],
) -> Option<&'a DrumPreset> {
    match choice {
        PickerChoice::BuiltIn(name) => DrumPreset::built_in()
            .iter()
            .find(|preset| preset.name == *name),
        PickerChoice::Saved { kind, name } if kind == DRUMS_KIND => {
            saved.iter().find(|preset| preset.name == *name)
        }
        _ => None,
    }
}

/// The General MIDI family `program` belongs to ("Guitar", "Bass", ...).
pub(super) fn program_family(program: u8) -> Option<&'static str> {
    FAMILIES
        .iter()
        .find(|(_, first, last)| (*first..=*last).contains(&program))
        .map(|(family, ..)| *family)
}

/// The program (or drum kit) a General MIDI row chooses; `None` for a tone row.
pub(super) fn choice_program(choice: &PickerChoice) -> Option<u8> {
    match choice {
        PickerChoice::Program(program) | PickerChoice::DrumKit(program) => Some(*program),
        PickerChoice::BuiltIn(_) | PickerChoice::Saved { .. } => None,
    }
}

/// The percussion bank's kits and kit names, shared with the model diff.
pub(super) use gscore_model::{DRUM_KITS, drum_kit_name};

/// The percussion bank's kits, grouped as one family.
fn drum_kit_rows(program: u8) -> Vec<PickerRow> {
    DRUM_KITS
        .iter()
        .map(|&(kit, name)| PickerRow {
            group: Some("Drum kits"),
            choice: PickerChoice::DrumKit(kit),
            label: format!("{kit}: {name}"),
            hint: format!("General MIDI drum kit {name} (the percussion bank)"),
            selected: kit == program,
            default: false,
        })
        .collect()
}

/// The user's saved tones first (they are the defaults), then the built-in library by
/// family; the current tone is highlighted and the tone its preset starts on marked.
pub(super) fn tone_rows(
    selected: Option<&PickerChoice>,
    default_tone: Option<&str>,
    saved: &[ChainPreset],
) -> Vec<PickerRow> {
    tone_rows_of(selected, default_tone, saved, tone_library::all())
}

/// [`tone_rows`] with `built_in` as the built-in library.
fn tone_rows_of(
    selected: Option<&PickerChoice>,
    default_tone: Option<&str>,
    saved: &[ChainPreset],
    built_in: &[tone_library::BuiltInTone],
) -> Vec<PickerRow> {
    let mut rows: Vec<PickerRow> = Vec::new();
    let mut saved: Vec<&ChainPreset> = saved.iter().collect();
    saved.sort_by_cached_key(|preset| preset.name.to_lowercase());
    for preset in saved {
        let choice = PickerChoice::Saved {
            kind: preset.kind.clone(),
            name: preset.name.clone(),
        };
        rows.push(PickerRow {
            group: Some("Saved"),
            label: preset.name.clone(),
            hint: format!(
                "Your saved tone \"{}\" ({} strings)",
                preset.name,
                preset.kind.as_str()
            ),
            selected: selected == Some(&choice),
            default: default_tone == Some(preset.name.as_str()),
            choice,
        });
    }
    for family in ToneFamily::ALL {
        for tone in built_in.iter().filter(|tone| tone.family == family) {
            let choice = PickerChoice::BuiltIn(tone.name.clone());
            rows.push(PickerRow {
                group: Some(family.label()),
                label: tone.name.to_owned(),
                hint: tone.description.to_owned(),
                selected: selected == Some(&choice),
                default: default_tone == Some(tone.name.as_str()),
                choice,
            });
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::settings::StringSound;

    #[test]
    fn the_programs_are_grouped_by_family_and_the_current_one_is_highlighted() {
        let rows = general_midi_rows(27, false);
        assert_eq!(rows.len(), 128);
        assert_eq!(rows.first().and_then(|row| row.group), Some("Piano"));
        let guitar = rows
            .iter()
            .find(|row| row.choice == PickerChoice::Program(24))
            .expect("the first guitar");
        assert_eq!(guitar.group, Some("Guitar"));
        assert_eq!(guitar.label, "24: Nylon Str Guitar");
        assert!(rows.iter().filter(|row| row.selected).count() == 1);
        assert!(
            rows.iter()
                .find(|row| row.selected)
                .is_some_and(|row| row.choice == PickerChoice::Program(27))
        );
        // Every family's first row carries its header exactly once.
        let mut headers: Vec<&str> = Vec::new();
        for row in &rows {
            if let Some(group) = row.group
                && headers.last() != Some(&group)
            {
                headers.push(group);
            }
        }
        assert_eq!(headers.len(), FAMILIES.len());
        assert_eq!(headers.first(), Some(&"Piano"));
        assert_eq!(headers.last(), Some(&"Sound effects"));
    }

    #[test]
    fn a_drum_track_lists_the_bands_kits() {
        let rows = general_midi_rows(8, true);
        assert_eq!(rows.len(), DRUM_KITS.len());
        assert_eq!(rows[0].label, "0: Standard");
        assert_eq!(rows[1].group, Some("Drum kits"));
        assert!(rows[1].selected, "Room is chosen");
        assert!(
            rows.iter()
                .all(|row| matches!(row.choice, PickerChoice::DrumKit(_)))
        );
    }

    /// A small library: one tone per family, named for it, in no family order.
    fn library() -> Vec<tone_library::BuiltInTone> {
        let tone = |name: &str, family| tone_library::BuiltInTone {
            name: name.to_owned(),
            family,
            description: format!("The {name} tone."),
            tone: crate::chain_settings::Tone {
                kind: gscore_play::StringKind::Electric,
                sound: StringSound::default(),
                chain: crate::chain_settings::ChainSetting::default(),
            },
        };
        vec![
            tone("Thump", ToneFamily::Bass),
            tone("Djent Tight", ToneFamily::HighGain),
            tone("Modern Metal Rhythm", ToneFamily::HighGain),
            tone("Sparkle", ToneFamily::Clean),
            tone("Grit", ToneFamily::Crunch),
            tone("Solo", ToneFamily::Lead),
            tone("Strum", ToneFamily::Acoustic),
        ]
    }

    #[test]
    fn of_built_in_tones_with_the_same_settings_the_tracks_default_is_current() {
        let library = library();
        let tone = &library[1].tone;
        // Every tone of the test library has the same settings.
        let named = |prefer| current_tone_choice_of(tone, None, prefer, &[], &library);
        assert_eq!(
            named(Some("Modern Metal Rhythm")),
            Some(PickerChoice::BuiltIn("Modern Metal Rhythm".to_owned()))
        );
        assert_eq!(named(None), Some(PickerChoice::BuiltIn("Thump".to_owned())));
        assert_eq!(
            named(Some("Not in the library")),
            Some(PickerChoice::BuiltIn("Thump".to_owned()))
        );
    }

    /// A saved electric tone with the electric's default sound, as an older settings file
    /// keeps it: without the knobs added since.
    fn old_saved(name: &str) -> ChainPreset {
        let sound = StringSound {
            inharmonicity: None,
            fretted_sustain: None,
            treble_corner: None,
            ..StringSound::default()
        };
        ChainPreset {
            name: name.to_owned(),
            kind: "electric".to_owned(),
            sound,
            chain: crate::chain_settings::ChainSetting::default(),
            engine: String::new(),
        }
    }

    #[test]
    fn a_saved_tone_without_the_newer_knobs_is_current_when_the_track_plays_it() {
        let saved = old_saved("Old Lead");
        // What the track plays once the saved tone is chosen: the knobs filled in.
        let tone = saved_tone(&saved).expect("an electric tone");
        assert_ne!(tone.sound, saved.sound, "the test needs knobs to fill in");
        let saved_choice = PickerChoice::Saved {
            kind: "electric".to_owned(),
            name: "Old Lead".to_owned(),
        };
        assert_eq!(
            current_tone_choice_of(&tone, None, None, std::slice::from_ref(&saved), &[]),
            Some(saved_choice.clone())
        );
        assert_eq!(
            current_tone_choice_of(
                &tone,
                Some(&saved_choice),
                None,
                std::slice::from_ref(&saved),
                &[]
            ),
            Some(saved_choice)
        );
    }

    #[test]
    fn a_drum_kits_program_names_its_kit() {
        assert_eq!(drum_kit_name(0), "Standard");
        assert_eq!(drum_kit_name(8), "Room");
        assert_eq!(drum_kit_name(25), "TR-808");
        assert_eq!(drum_kit_name(1), "Drum kit", "a program without a kit");
    }

    #[test]
    fn of_a_saved_and_a_built_in_tone_with_the_same_settings_the_clicked_one_is_current() {
        let library = library();
        let saved = vec![old_saved("Metal Guitar 1"), old_saved("Metal Guitar 2")];
        // Every tone of the test library and both saved ones sound the same.
        let tone = saved_tone(&saved[1]).expect("an electric tone");
        assert_eq!(library[2].tone, tone);
        let second = PickerChoice::Saved {
            kind: "electric".to_owned(),
            name: "Metal Guitar 2".to_owned(),
        };
        let current = |chosen: Option<&PickerChoice>| {
            current_tone_choice_of(&tone, chosen, None, &saved, &library)
        };
        assert_eq!(current(Some(&second)), Some(second.clone()));
        let built_in = PickerChoice::BuiltIn("Modern Metal Rhythm".to_owned());
        assert_eq!(current(Some(&built_in)), Some(built_in));
        // Nothing clicked: the built-in tone, as before.
        assert_eq!(
            current(None),
            Some(PickerChoice::BuiltIn("Thump".to_owned()))
        );
        // The clicked tone no longer matches (the track's tone was changed since): the one
        // that matches is current.
        let mut changed = tone.clone();
        changed.chain.output_db = 3.0;
        let mut changed_saved = saved.clone();
        changed_saved[0].chain.output_db = 3.0;
        assert_eq!(
            current_tone_choice_of(&changed, Some(&second), None, &changed_saved, &library),
            Some(PickerChoice::Saved {
                kind: "electric".to_owned(),
                name: "Metal Guitar 1".to_owned(),
            })
        );
    }

    #[test]
    fn the_tone_rows_hold_the_saved_ones_first_then_every_built_in_tone() {
        let library = library();
        let saved = ChainPreset {
            name: "My Lead".to_owned(),
            kind: "electric".to_owned(),
            sound: StringSound::default(),
            chain: crate::chain_settings::ChainSetting::default(),
            engine: String::new(),
        };
        let selected = PickerChoice::BuiltIn("Djent Tight".to_owned());
        let rows = tone_rows_of(
            Some(&selected),
            Some("Modern Metal Rhythm"),
            std::slice::from_ref(&saved),
            &library,
        );
        assert_eq!(rows.len(), library.len() + 1);
        assert_eq!(rows.first().and_then(|row| row.group), Some("Saved"));
        assert_eq!(rows.first().map(|row| row.label.as_str()), Some("My Lead"));
        // Exactly one row is current, and the preset's default is marked separately.
        assert_eq!(rows.iter().filter(|row| row.selected).count(), 1);
        assert_eq!(rows.iter().filter(|row| row.default).count(), 1);
        assert!(
            rows.iter()
                .find(|row| row.default)
                .is_some_and(|row| row.label == "Modern Metal Rhythm")
        );
        // A saved default is marked on its own row.
        let saved_default = tone_rows_of(
            Some(&PickerChoice::Saved {
                kind: "electric".to_owned(),
                name: "My Lead".to_owned(),
            }),
            Some("My Lead"),
            std::slice::from_ref(&saved),
            &library,
        );
        assert!(
            saved_default
                .first()
                .is_some_and(|row| row.default && row.selected)
        );
        // The families appear in their own order, each as one header per group.
        let groups: Vec<&str> = rows.iter().filter_map(|row| row.group).collect();
        let mut unique: Vec<&str> = Vec::new();
        for group in groups {
            if unique.last() != Some(&group) {
                unique.push(group);
            }
        }
        assert_eq!(
            unique,
            vec![
                "Saved",
                "Clean",
                "Crunch",
                "Lead",
                "High gain",
                "Acoustic",
                "Bass"
            ]
        );
    }

    #[test]
    fn the_filter_searches_names_hints_and_groups() {
        let rows = general_midi_rows(27, false);
        let matching = |filter: &str| {
            rows.iter()
                .filter(|row| matches(row, filter))
                .map(|row| row.label.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(matching("").len(), 128);
        assert_eq!(matching("nylon"), vec!["24: Nylon Str Guitar"]);
        assert!(matching("guitar").len() > 1, "the family is searched");
        assert!(matching("no such sound").is_empty());
        assert_eq!(matching("  NYLON  "), vec!["24: Nylon Str Guitar"]);
        let tones = tone_rows_of(None, None, &[], &library());
        // The embedded library lists every one of its tones, whatever it holds.
        assert_eq!(tone_rows(None, None, &[]).len(), tone_library::all().len());
        let found = tones
            .iter()
            .filter(|row| matches(row, "djent"))
            .map(|row| row.label.as_str())
            .collect::<Vec<_>>();
        assert_eq!(found, vec!["Djent Tight"]);
    }
}
