//! The song grid's header above the track column (add a track, delete the shown one, move
//! it up or down) and its master row below the tracks: the score's own mute, solo, volume
//! and pan, which line up with the track rows' own controls.

use egui::{Align2, FontId, Rect, RichText, Sense, pos2, vec2};
use gscore_edit::{ActionId, Command, Keymap};
use gscore_model::{MASTER_UNITY, MasterMix, TrackIndex};

use super::lane::{LaneKind, LaneOwner};
use super::rows::TrackRow;
use super::{GridAction, GridView, NearSections, ROW_HEIGHT, RULER_HEIGHT, mixer};
use crate::app::icons::{self, Icon};
use crate::app::media::{ColorRow, MediaState};
use crate::app::style;

/// The header cell: the track actions, and in the grid view (`near`) the jumps to the sections
/// beside the bars in view, the sync strip, the video and the zoom. Returns where a jump
/// scrolls the grid to.
pub(super) fn header(
    ui: &mut egui::Ui,
    rows: &[TrackRow],
    view: GridView,
    near: Option<NearSections>,
    keymap: &Keymap,
    actions: &mut Vec<GridAction>,
) -> Option<f32> {
    let mut jump = None;
    let (rect, _) = ui.allocate_exact_size(vec2(view.track_column, RULER_HEIGHT), Sense::hover());
    // The panel's title bar already says "Tracks".
    let shown = view.shown_track;
    let after = shown.saturating_add(1);
    let button_at = |slot: f32| {
        Rect::from_min_size(
            pos2(rect.left() + 2.0 + slot * 27.0, rect.top()),
            vec2(26.0, rect.height()),
        )
    };
    let mut bar = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    bar.scope_builder(
        egui::UiBuilder::new()
            .max_rect(button_at(0.0))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            let (icon, label, tip) = if view.mixer {
                (Icon::Grid, "Grid view", "Show the measure grid")
            } else {
                (Icon::Mixer, "Mixer view", "Show the mixer")
            };
            let tip = format!(
                "{tip}{}",
                crate::app::toolbar::key_hint(keymap, ActionId::ToggleMixer)
            );
            if icons::toolbar_button(ui, icon, label, &tip).clicked() {
                actions.push(GridAction::ToggleMixer);
            }
        },
    );
    bar.scope_builder(
        egui::UiBuilder::new()
            .max_rect(button_at(1.0))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            let tip = format!(
                "Add a track after the shown one{}",
                crate::app::toolbar::key_hint(keymap, ActionId::AddTrack)
            );
            if icons::toolbar_button(ui, Icon::Add, "New track", &tip).clicked() {
                actions.push(GridAction::NewTrack { at: after });
            }
        },
    );
    bar.scope_builder(
        egui::UiBuilder::new()
            .max_rect(button_at(2.0))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            ui.add_enabled_ui(rows.len() > 1, |ui| {
                if icons::toolbar_button(
                    ui,
                    Icon::Delete,
                    "Delete the shown track",
                    "Delete the shown track",
                )
                .on_disabled_hover_text(
                    "Delete the shown track\nA song needs at least one track, and the master stays",
                )
                .clicked()
                {
                    actions.push(GridAction::Command {
                        command: Command::DeleteTrack {
                            track: TrackIndex::new(shown),
                        },
                        merge: false,
                    });
                }
            });
        },
    );
    bar.scope_builder(
        egui::UiBuilder::new()
            .max_rect(button_at(3.0))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            ui.add_enabled_ui(shown > 0 && shown < rows.len(), |ui| {
                if icons::toolbar_button(
                    ui,
                    Icon::MoveUp,
                    "Move track up",
                    "Move the shown track up",
                )
                .on_disabled_hover_text(if shown == 0 {
                    "Move the shown track up\nIt is the first track"
                } else {
                    "Move the shown track up\nThe master stays below the tracks"
                })
                .clicked()
                {
                    let to = shown.saturating_sub(1);
                    actions.push(GridAction::CommandShowing {
                        command: Command::MoveTrack {
                            from: TrackIndex::new(shown),
                            to: TrackIndex::new(to),
                        },
                        track: to,
                    });
                }
            });
        },
    );
    bar.scope_builder(
        egui::UiBuilder::new()
            .max_rect(button_at(4.0))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            ui.add_enabled_ui(after < rows.len(), |ui| {
                if icons::toolbar_button(
                    ui,
                    Icon::MoveDown,
                    "Move track down",
                    "Move the shown track down",
                )
                .on_disabled_hover_text(if shown < rows.len() {
                    "Move the shown track down\nIt is the last track"
                } else {
                    "Move the shown track down\nThe master stays below the tracks"
                })
                .clicked()
                {
                    actions.push(GridAction::CommandShowing {
                        command: Command::MoveTrack {
                            from: TrackIndex::new(shown),
                            to: TrackIndex::new(after),
                        },
                        track: after,
                    });
                }
            });
        },
    );
    // A sound switch and the sounds it names (when the header has room for it).
    bar.scope_builder(
        egui::UiBuilder::new()
            .max_rect(button_at(5.0))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            let tip = format!(
                "Sound automation: where the shown track switches sounds{}",
                crate::app::toolbar::key_hint(keymap, ActionId::SoundAutomation)
            );
            if ui
                .add_sized(
                    vec2(26.0, rect.height()),
                    egui::Button::new(RichText::new("A").strong()),
                )
                .on_hover_text(tip)
                .clicked()
            {
                actions.push(GridAction::SoundAutomation);
            }
        },
    );
    // The right end of the header in the grid view: the sync strip's toggle, the video's
    // show/hide eye, and the grid's zoom (the score's magnifier buttons and its 100 %
    // reset). The mixer view's columns are the faders instead.
    if !view.mixer {
        let zoom_width = 106.0;
        let zoom_left = rect.right() - 8.0 - zoom_width;
        let video_left = zoom_left - 8.0 - 26.0;
        let strip_left = video_left - 6.0 - 26.0;
        let jumps = Rect::from_min_size(
            pos2(strip_left - 10.0 - 54.0, rect.top()),
            vec2(54.0, rect.height()),
        );
        // A narrow track column has no room for them.
        if let Some(near) = near.filter(|_| jumps.left() > button_at(5.0).right()) {
            jump = section_jumps(&mut bar, jumps, near);
        }
        bar.scope_builder(
            egui::UiBuilder::new()
                .max_rect(Rect::from_min_size(
                    pos2(strip_left, rect.top()),
                    vec2(26.0, rect.height()),
                ))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                ui.add_enabled_ui(view.sync_strip_available, |ui| {
                    // Green with a recording that plays, as the video's icon beside it is
                    // red with a video.
                    let tip = match (view.audio_linked, view.audio_found) {
                        (_, true) => "Show or hide the recording's sync strip\nAudio is linked",
                        (true, false) => {
                            "Show or hide the recording's sync strip\n\
                             Audio is linked, but not loaded"
                        }
                        (false, false) => {
                            "Show or hide the recording's sync strip\nNo audio is linked"
                        }
                    };
                    if icons::toggle_button_found(
                        ui,
                        Icon::Waveform,
                        "Sync strip",
                        tip,
                        view.sync_strip,
                        view.audio_found,
                    )
                    .on_disabled_hover_text("Open a song to show its sync strip")
                    .clicked()
                    {
                        actions.push(GridAction::ToggleSyncStrip);
                    }
                });
            },
        );
        // Right of the strip: the video's eye, present only while a video is linked (the
        // strip keeps the control that links one).
        bar.scope_builder(
            egui::UiBuilder::new()
                .max_rect(Rect::from_min_size(
                    pos2(video_left, rect.top()),
                    vec2(26.0, rect.height()),
                ))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                let eye = ui
                    .add_enabled_ui(view.video_linked, |ui| {
                        // A linked video shows YouTube's red icon, so the user sees the
                        // song has one (instead of a notification each time it opens).
                        let icon = if view.video_linked {
                            Icon::YouTube
                        } else {
                            Icon::Video
                        };
                        icons::toggle_button(
                            ui,
                            icon,
                            "Video",
                            "Show or hide the video window",
                            view.video_shown,
                        )
                    })
                    .inner;
                if eye.clicked() {
                    actions.push(GridAction::ToggleVideo);
                }
                eye.on_disabled_hover_text(if view.video_available {
                    "Show or hide the video window\nLink a YouTube video first"
                } else {
                    "Show or hide the video window\nThis build has no video player"
                });
            },
        );
        // Only the measure columns change width; the squares stretch or shrink.
        let group =
            Rect::from_min_size(pos2(zoom_left, rect.top()), vec2(zoom_width, rect.height()));
        bar.scope_builder(
            egui::UiBuilder::new()
                .max_rect(group)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let step = crate::state::GRID_ZOOM_STEP;
                let (min, max) = crate::state::GRID_ZOOM_RANGE;
                ui.add_enabled_ui(view.zoom > min, |ui| {
                    if icons::toolbar_button(
                        ui,
                        Icon::ZoomOut,
                        "Zoom the grid out",
                        "Smaller measure squares, to see the whole song",
                    )
                    .on_disabled_hover_text(
                        "Zoom the grid out\nThe squares are as small as they get",
                    )
                    .clicked()
                    {
                        actions.push(GridAction::SetGridZoom(view.zoom / step));
                    }
                });
                let text = format!("{:.0} %", view.zoom * 100.0);
                let reset = ui
                    .add_enabled(
                        view.zoom != 1.0,
                        egui::Button::new(RichText::new(&text).size(11.0))
                            .min_size(vec2(46.0, 22.0)),
                    )
                    .on_hover_text("Back to 100 %")
                    .on_disabled_hover_text("The grid is at 100 %");
                ui.ctx().accesskit_node_builder(reset.id, |node| {
                    node.set_label(format!("Grid zoom: {text}"));
                });
                if reset.clicked() {
                    actions.push(GridAction::SetGridZoom(1.0));
                }
                ui.add_enabled_ui(view.zoom < max, |ui| {
                    if icons::toolbar_button(
                        ui,
                        Icon::ZoomIn,
                        "Zoom the grid in",
                        "Larger measure squares",
                    )
                    .on_disabled_hover_text(
                        "Zoom the grid in\nThe squares are as large as they get",
                    )
                    .clicked()
                    {
                        actions.push(GridAction::SetGridZoom(view.zoom * step));
                    }
                });
            },
        );
    }
    jump
}

/// The two buttons in `rect` that scroll the grid to the section before or after the bars in
/// view; the cursor stays. Returns where to.
fn section_jumps(ui: &mut egui::Ui, rect: Rect, near: NearSections) -> Option<f32> {
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    let place = egui::UiBuilder::new().max_rect(rect).layout(layout);
    let jumps = [
        (
            Icon::PreviousBar,
            "Scroll to the previous section",
            near.previous,
            "The song's start is in view",
        ),
        (
            Icon::NextBar,
            "Scroll to the next section",
            near.next,
            "No further section to scroll to",
        ),
    ];
    let mut jump = None;
    ui.scope_builder(place, |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (icon, label, to, off) in jumps {
            let off = if near.any {
                off
            } else {
                "The song has no sections"
            };
            ui.add_enabled_ui(to.is_some(), |ui| {
                let button = icons::toolbar_button(ui, icon, label, label);
                if button
                    .on_disabled_hover_text(format!("{label}\n{off}"))
                    .clicked()
                {
                    jump = to;
                }
            });
        }
    });
    jump
}

/// A small mute or solo toggle like a row's; true when clicked.
fn toggle(ui: &mut egui::Ui, rect: Rect, which: Toggle, label: &str, on: bool, tip: &str) -> bool {
    let button = match which {
        Toggle::Mute => style::mute_button(on),
        Toggle::Solo => style::solo_button(on),
    };
    let response = ui.put(rect, button).on_hover_text(tip);
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_label(label));
    response.clicked()
}

/// Which of a row's two toggles a call draws.
#[derive(Clone, Copy)]
enum Toggle {
    Mute,
    Solo,
}

/// The master row: the score's own mute and solo, and the volume and pan of all tracks
/// together. It is the score's source row, beside the Audio and Video rows.
#[allow(clippy::too_many_arguments)]
pub(super) fn master_row(
    ui: &mut egui::Ui,
    view: GridView,
    changes: [bool; 3],
    master: MasterMix,
    level: f32,
    media: Option<&MediaState>,
    mixer_state: &mut super::MixerState,
    actions: &mut Vec<GridAction>,
) {
    let size = vec2(view.track_column, ROW_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.context_menu(|ui| {
        let owner = LaneOwner::Master;
        super::lane::row_menu(ui, owner, &LaneKind::MASTER, &changes, view, actions);
    });
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label("Master row");
        node.set_role(egui::Role::Group);
    });
    // Widgets in a child limited to the row, like the track rows (see `rows.rs`).
    let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(rect));
    let visuals = ui.visuals().clone();
    ui.painter().text(
        pos2(rect.left() + 14.0, rect.center().y),
        Align2::LEFT_CENTER,
        "Master",
        FontId::proportional(12.0),
        visuals.strong_text_color(),
    );
    super::rows::color_swatch(
        ui,
        rect,
        ColorRow::Master,
        media,
        view,
        view.song_heard,
        actions,
    );
    // The score is a source of its own, as the Audio and Video rows are: its mute silences
    // its notes (the tracks keep their own mute and solo), and its solo silences the media.
    let state = media.cloned().unwrap_or_default();
    let mute = !state.song_muted;
    if toggle(
        ui,
        mixer::mute_rect(rect),
        Toggle::Mute,
        "Mute score",
        state.song_muted,
        if mute {
            "Silence the score's notes (its tracks keep their own mute and solo)"
        } else {
            "Hear the score's notes again"
        },
    ) {
        actions.push(GridAction::SetMedia {
            state: state.song_mute_toggled().to_json(),
            merge: false,
        });
    }
    let solo = !state.song_soloed;
    if toggle(
        ui,
        mixer::solo_rect(rect),
        Toggle::Solo,
        "Solo score",
        state.song_soloed,
        if solo {
            "Hear only the score (the Audio and Video rows go silent)"
        } else {
            "Unsolo the score"
        },
    ) {
        actions.push(GridAction::SetMedia {
            state: state.song_solo_toggled().to_json(),
            merge: false,
        });
    }
    let volume_rect = mixer::volume_rect(rect);
    let mut volume = master.volume;
    let fader = mixer::volume_fader(
        ui,
        volume_rect,
        &mut volume,
        mixer_state,
        usize::MAX,
        MASTER_UNITY,
    );
    let slider = fader.response.clone();
    let reset = fader.reset;
    ui.ctx()
        .accesskit_node_builder(slider.id, |node| node.set_label("Master volume"));
    let slider = slider.on_hover_text(format!(
        "Volume of all tracks: {} (double-click: 0 dB)",
        mixer::db_text(volume, MASTER_UNITY)
    ));
    // A press starts a new undo step; the release needs no boundary of its own, so a double
    // click's reset can continue its first press as one step.
    if slider.drag_started() && !(fader.double || reset) {
        actions.push(GridAction::BreakMerge);
    }
    if (slider.changed() || reset) && volume != master.volume {
        let command = Command::SetMasterVolume { volume };
        if reset {
            // The whole double click is one undo step: the reset completes its first press.
            actions.push(GridAction::JoinPrevious(Box::new(GridAction::Command {
                command,
                merge: true,
            })));
        } else {
            let merge = slider.dragged() && !slider.drag_started() && !slider.clicked();
            actions.push(GridAction::Command { command, merge });
        }
    }
    mixer::db_field(
        ui,
        mixer::db_rect(rect),
        &mut mixer_state.editing_db,
        usize::MAX,
        volume,
        MASTER_UNITY,
        slider.dragged(),
        "Master volume",
        |volume| {
            actions.push(GridAction::Command {
                command: Command::SetMasterVolume { volume },
                merge: false,
            });
        },
    );
    let pan_rect = mixer::pan_rect(rect);
    let knob = mixer::pan_knob(ui, pan_rect, master.pan, usize::MAX, "Master pan");
    if knob.boundary {
        actions.push(GridAction::BreakMerge);
    }
    if let Some((pan, merge)) = knob.change {
        actions.push(GridAction::Command {
            command: Command::SetMasterPan { pan },
            merge,
        });
    }
    mixer::paint_activity(ui, mixer::activity_rect(rect), level);
    let meter = mixer::activity_rect(rect);
    let response = ui.interact(meter, ui.scope_id().with("master_activity"), Sense::hover());
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label("Output activity master");
    });
    response.on_hover_text("Output activity (estimated from recent notes)");
}
