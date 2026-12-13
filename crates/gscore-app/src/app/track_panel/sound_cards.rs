//! The Sounds section's cards: one card per sound of the track ("1. Clean", "2. Lead").
//! A card's name is renamed by clicking it; beside it the tone list (a drop-down) and the
//! speaker that pins the track to the sound during playback. Below, what plays the sound and its chain's blocks as their symbols;
//! the unfolded card (the sound being edited) shows its full controls.

use egui::{Color32, Margin, Rect, RichText, Sense, Stroke, vec2};

use super::super::icons::{self, Icon};
use super::super::style;
use super::super::tone_picker::{PickerChoice, PickerRow};
use crate::chain_settings::BlockChoice;

/// What plays a sound, drawn at the start of its chain.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Source {
    /// Modelled strings of this kind.
    Strings(gscore_play::StringKind),
    /// The MIDI synth, a MIDI output or a plugin instrument.
    Synth,
}

/// What one card shows.
#[derive(Debug, Clone)]
pub(super) struct SoundCard {
    /// The sound's name ("Clean").
    pub(super) name: String,
    /// What plays it, and how it is called ("Electric strings", "Distortion Guitar").
    pub(super) source: (Source, String),
    /// The blocks of its chain, in order: each one's place in the chain, what it is and
    /// whether it is bypassed.
    pub(super) blocks: Vec<(usize, BlockChoice, bool)>,
    /// The tones (or programs) its drop-down offers; empty when it has none.
    pub(super) tones: Vec<PickerRow>,
}

/// What the cards ask for; the panel carries it out after drawing.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum CardAction {
    /// Edit this sound (its card unfolds).
    Select(usize),
    /// Fold or unfold the card being edited.
    ToggleFold,
    /// Give this sound the tone (or program) chosen in its drop-down.
    ChooseTone(usize, PickerChoice),
    /// Pin the track to this sound during playback, or unpin it.
    Pin(usize),
    /// Open the Sound chain window on this sound, at a place of its chain (`None`: the
    /// strings).
    OpenChain(usize, Option<usize>),
    /// Delete this sound (a track keeps at least one).
    Delete(usize),
    /// Move a sound to another place (dragged onto that card).
    Move(usize, usize),
    /// Start renaming this sound.
    StartRename(usize),
    /// Rename this sound.
    Rename(usize, String),
    /// Stop renaming without a change.
    CancelRename,
    /// Add a sound with the tone (or program) chosen in the "+" list, named after it; with
    /// no list (a plugin instrument), a copy of the one edited.
    Add(Option<(PickerChoice, String)>),
    /// Open the Sound automation window.
    OpenAutomation,
}

/// How the cards are drawn now.
pub(super) struct CardsState<'a> {
    /// The sound being edited.
    pub(super) selected: usize,
    /// Whether its card is unfolded.
    pub(super) unfolded: bool,
    /// The sound the track is pinned to, if any.
    pub(super) pinned: Option<usize>,
    /// The sound being renamed and the name typed so far.
    pub(super) renaming: &'a mut Option<(usize, String)>,
    /// How many sounds the track has.
    pub(super) count: usize,
}

/// The section title's buttons: "A" opens the Sound automation window, "+" lists the
/// `tones` a new sound can start with (drawn right to left).
pub(super) fn header_actions(
    ui: &mut egui::Ui,
    automation_keys: &str,
    tones: &[PickerRow],
    actions: &mut Vec<CardAction>,
) {
    let automation = ui
        .add(egui::Button::new(RichText::new("A").strong()).min_size(vec2(22.0, 20.0)))
        .on_hover_text(format!(
            "Sound automation: where the song switches sounds{automation_keys}"
        ));
    ui.ctx().accesskit_node_builder(automation.id, |node| {
        node.set_label("Sound automation");
    });
    if automation.clicked() {
        actions.push(CardAction::OpenAutomation);
    }
    let add = icons::button(
        ui,
        Icon::Add,
        "Add a sound",
        if tones.is_empty() {
            "Add a sound, a copy of the one you edit"
        } else {
            "Add a sound: choose the tone it starts with"
        },
    );
    if tones.is_empty() {
        if add.clicked() {
            actions.push(CardAction::Add(None));
        }
        return;
    }
    egui::Popup::menu(&add).show(|ui| {
        ui.label(RichText::new("Add a sound with the tone").small().weak());
        tone_list(ui, tones, |choice, label| {
            actions.push(CardAction::Add(Some((choice, label))));
        });
    });
}

/// The tones (or programs) as a scrolling list grouped as in the Tone presets table;
/// `chosen` gets the one clicked, and the menu closes.
fn tone_list(ui: &mut egui::Ui, tones: &[PickerRow], mut chosen: impl FnMut(PickerChoice, String)) {
    egui::ScrollArea::vertical()
        .max_height(320.0)
        .show(ui, |ui| {
            ui.set_min_width(200.0);
            let mut last_group = None;
            for row in tones {
                if row.group.is_some() && row.group != last_group {
                    if last_group.is_some() {
                        ui.add_space(2.0);
                    }
                    ui.label(RichText::new(row.group.unwrap_or_default()).small().weak());
                    last_group = row.group;
                }
                let label = ui
                    .selectable_label(row.selected, &row.label)
                    .on_hover_text(&row.hint);
                if label.clicked() {
                    chosen(row.choice.clone(), row.label.clone());
                    ui.close();
                }
            }
        });
}

/// A card per sound. `body` draws the edited sound's full controls inside its card.
pub(super) fn cards(
    ui: &mut egui::Ui,
    cards: &[SoundCard],
    mut state: CardsState<'_>,
    body: impl FnOnce(&mut egui::Ui),
) -> Vec<CardAction> {
    let mut actions = Vec::new();
    let mut body = Some(body);
    let tokens = style::tokens(ui);
    state.count = cards.len();
    // Dragging a card by its free space moves the sound onto the place of the card it is
    // let go on. The cards' places of the last frame take the drag (beneath their
    // buttons, so a click still reaches those).
    let rects_id = ui.scope_id().with("sound_card_rects");
    let drag_id = ui.scope_id().with("sound_card_drag");
    let old_rects: Vec<Rect> = ui.data(|data| data.get_temp(rects_id)).unwrap_or_default();
    let mut dragging: Option<usize> = ui.data(|data| data.get_temp(drag_id)).flatten();
    let pointer = ui.input(|input| input.pointer.interact_pos());
    let target = dragging.and_then(|from| {
        let pointer = pointer?;
        old_rects
            .iter()
            .position(|rect| rect.contains(pointer))
            .filter(|&to| to != from && to < cards.len())
    });
    let mut dropped = false;
    let mut rects = Vec::with_capacity(cards.len());
    for (index, card) in cards.iter().enumerate() {
        let selected = index == state.selected;
        if cards.len() > 1
            && let Some(rect) = old_rects.get(index)
        {
            let grip = ui
                .interact(*rect, drag_id.with(index), Sense::drag())
                .on_hover_cursor(egui::CursorIcon::Grab);
            if grip.drag_started() {
                dragging = Some(index);
            }
            if grip.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            }
            if grip.drag_stopped() {
                dropped = true;
            }
        }
        let outline = if target == Some(index) {
            Stroke::new(2.0, tokens.accent)
        } else if selected {
            Stroke::new(1.0, tokens.accent.gamma_multiply(0.7))
        } else {
            Stroke::new(1.0, tokens.line)
        };
        // The panel's own colour inside an outline: the block rows of the unfolded card
        // keep the raised colour they have everywhere else.
        let fill = if dragging == Some(index) {
            tokens.control_hover
        } else {
            tokens.panel
        };
        let frame = egui::Frame::new()
            .fill(fill)
            .stroke(outline)
            .corner_radius(6)
            .inner_margin(Margin::symmetric(8, 6));
        let shown = frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            title_row(ui, index, card, &mut state, &mut actions);
            chain_row(ui, index, card, selected && state.unfolded, &mut actions);
            if selected
                && state.unfolded
                && let Some(draw) = body.take()
            {
                ui.add_space(4.0);
                draw(ui);
            }
        });
        rects.push(shown.response.rect);
        ui.add_space(2.0);
    }
    if dropped {
        if let (Some(from), Some(to)) = (dragging, target) {
            actions.push(CardAction::Move(from, to));
        }
        dragging = None;
    }
    ui.data_mut(|data| {
        data.insert_temp(rects_id, rects);
        data.insert_temp(drag_id, dragging);
    });
    actions
}

/// "1. Clean" (click to rename), the tone drop-down, the speaker and (for a further
/// sound) the trash can.
fn title_row(
    ui: &mut egui::Ui,
    index: usize,
    card: &SoundCard,
    state: &mut CardsState<'_>,
    actions: &mut Vec<CardAction>,
) {
    let number = index.saturating_add(1);
    let pinned = state.pinned == Some(index);
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let tip = if pinned {
                "Playing only this sound: the switches are ignored. Click to follow them again"
            } else {
                "Play only this sound, ignoring the switches"
            };
            // A track keeps at least one sound.
            if state.count > 1
                && icons::card_button(
                    ui,
                    Icon::Delete,
                    &format!("Delete sound {number}"),
                    "Delete this sound and the places the song switches to it",
                )
                .clicked()
            {
                actions.push(CardAction::Delete(index));
            }
            if icons::card_accent_button(
                ui,
                Icon::Volume,
                &format!("Play only sound {number}"),
                tip,
                pinned,
            )
            .clicked()
            {
                actions.push(CardAction::Pin(index));
            }
            if !card.tones.is_empty() {
                tone_menu(ui, index, card, actions);
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                name(ui, index, card, state.renaming, actions);
            });
        });
    });
}

/// The ⇕ button and its drop-down of tones (or programs), grouped as in the tone list.
fn tone_menu(ui: &mut egui::Ui, index: usize, card: &SoundCard, actions: &mut Vec<CardAction>) {
    let button = icons::card_button(
        ui,
        Icon::Choose,
        &format!("Choose a tone for sound {}", index.saturating_add(1)),
        "Choose a tone for this sound",
    );
    egui::Popup::menu(&button).show(|ui| {
        tone_list(ui, &card.tones, |choice, _| {
            actions.push(CardAction::ChooseTone(index, choice));
        });
    });
}

/// The sound's number and name (a click renames it), or the field it is renamed in
/// (`renaming` holds the name typed so far).
fn name(
    ui: &mut egui::Ui,
    index: usize,
    card: &SoundCard,
    renaming: &mut Option<(usize, String)>,
    actions: &mut Vec<CardAction>,
) {
    let number = index.saturating_add(1);
    if let Some((_, typed)) = renaming.as_mut().filter(|(sound, _)| *sound == index) {
        let field = ui.add(
            egui::TextEdit::singleline(typed)
                .desired_width(ui.available_width())
                .hint_text("sound name"),
        );
        ui.ctx().accesskit_node_builder(field.id, |node| {
            node.set_label("Sound name");
        });
        if field.lost_focus() {
            if ui.input(|input| input.key_pressed(egui::Key::Escape)) || typed.trim().is_empty() {
                actions.push(CardAction::CancelRename);
            } else {
                actions.push(CardAction::Rename(index, typed.trim().to_owned()));
            }
        } else if !field.has_focus() {
            field.request_focus();
        }
        return;
    }
    let label = ui
        .add(
            egui::Label::new(RichText::new(format!("{number}. {}", card.name)).strong())
                .truncate()
                .sense(Sense::click()),
        )
        .on_hover_text("Click to rename");
    ui.ctx().accesskit_node_builder(label.id, |node| {
        node.set_label(format!("Rename sound {number}"));
        node.set_role(egui::Role::Button);
    });
    if label.clicked() {
        actions.push(CardAction::Select(index));
        actions.push(CardAction::StartRename(index));
    }
}

/// What plays the sound and its chain's blocks as their symbols, and the fold arrow.
fn chain_row(
    ui: &mut egui::Ui,
    index: usize,
    card: &SoundCard,
    unfolded: bool,
    actions: &mut Vec<CardAction>,
) {
    const SYMBOL: f32 = 24.0;
    let tokens = style::tokens(ui);
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if fold_arrow(ui, index, unfolded).clicked() {
                actions.push(if unfolded {
                    CardAction::ToggleFold
                } else {
                    CardAction::Select(index)
                });
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 1.0;
                // The chain is a button for the Sound chain window: hovering it lights the
                // row, and a click on a block opens the window at that block.
                let backdrop = ui.painter().add(egui::Shape::Noop);
                let ink = tokens.text_weak;
                let mut row;
                let mut hovered = false;
                let mut symbol = |ui: &mut egui::Ui,
                                  place: Option<usize>,
                                  tip: String,
                                  paint: &dyn Fn(&egui::Painter, Rect, Color32)|
                 -> Rect {
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(SYMBOL, SYMBOL), Sense::click());
                    let lit = response.hovered();
                    hovered |= lit;
                    paint(ui.painter(), rect, if lit { tokens.text } else { ink });
                    if lit {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    let tip = format!("{tip}: open the Sound chain window");
                    response
                        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &tip));
                    if response.on_hover_text(tip).clicked() {
                        actions.push(CardAction::OpenChain(index, place));
                    }
                    rect
                };
                let source = card.source.0;
                row = symbol(
                    ui,
                    None,
                    card.source.1.clone(),
                    &|painter, rect, color| match source {
                        Source::Strings(kind) => {
                            super::super::string_kinds::paint(
                                painter,
                                rect,
                                kind,
                                color,
                                tokens.panel,
                            );
                        }
                        Source::Synth => {
                            icons::paint(painter, rect.shrink(1.0), color, Icon::PianoKeys);
                        }
                    },
                );
                for &(place, block, bypassed) in &card.blocks {
                    if ui.available_width() < SYMBOL * 2.0 {
                        break;
                    }
                    let cable_rect = cable(ui, ink);
                    row = row.union(cable_rect);
                    let tip = if bypassed {
                        format!("{} (off)", block.label())
                    } else {
                        block.label().to_owned()
                    };
                    let rect = symbol(ui, Some(place), tip, &|painter, rect, color| {
                        let color = if bypassed {
                            color.gamma_multiply(0.4)
                        } else {
                            color
                        };
                        super::super::block_icons::paint(painter, rect, block, color);
                    });
                    row = row.union(rect);
                }
                // The cables between the symbols keep the row lit, so it does not flicker.
                if hovered || ui.rect_contains_pointer(row) {
                    ui.painter().set(
                        backdrop,
                        egui::Shape::rect_filled(
                            row.expand(3.0),
                            4.0,
                            ui.visuals().widgets.hovered.weak_bg_fill,
                        ),
                    );
                }
            });
        });
    });
}

/// The cable between two of a chain's symbols, as the Sound chain window draws it: a line
/// with a dot at each end.
fn cable(ui: &mut egui::Ui, ink: Color32) -> Rect {
    let (rect, _) = ui.allocate_exact_size(vec2(12.0, 24.0), Sense::hover());
    let (from, to) = (rect.left_center(), rect.right_center());
    ui.painter().line_segment([from, to], Stroke::new(1.2, ink));
    for end in [from, to] {
        ui.painter().circle_filled(end, 1.8, ink);
    }
    rect
}

/// The arrow that folds or unfolds a card.
fn fold_arrow(ui: &mut egui::Ui, index: usize, unfolded: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(20.0, 16.0), Sense::click());
    let label = if unfolded {
        format!("Fold sound {}", index.saturating_add(1))
    } else {
        format!("Unfold sound {}", index.saturating_add(1))
    };
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(label.as_str());
        node.set_role(egui::Role::Button);
    });
    let visuals = ui.style().interact(&response);
    if response.hovered() {
        ui.painter().rect_filled(rect, 3.0, visuals.weak_bg_fill);
    }
    paint_triangle(ui, rect, unfolded, visuals.fg_stroke.color);
    response.on_hover_text(if unfolded {
        "Fold this sound"
    } else {
        "Show this sound's settings"
    })
}

/// A small triangle pointing up (unfolded) or down.
fn paint_triangle(ui: &egui::Ui, rect: Rect, up: bool, color: Color32) {
    let c = rect.center();
    let (w, h) = (4.5, 3.0);
    let points = if up {
        vec![c + vec2(-w, h), c + vec2(w, h), c + vec2(0.0, -h)]
    } else {
        vec![c + vec2(-w, -h), c + vec2(w, -h), c + vec2(0.0, h)]
    };
    ui.painter()
        .add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
}
