//! The mixer view of the bottom panel: one channel strip per track, the reverb and
//! compressor buses and a master strip, with a fader, a decibel scale, an activity meter,
//! pan and the sends.

use egui::{Align2, Color32, FontId, Rect, Sense, Stroke, UiBuilder, pos2, vec2};
use gscore_edit::Command;
use gscore_model::{MASTER_UNITY, MasterMix, TrackIndex};

use crate::chain_settings::DrumPart;
use crate::settings::{ChorusBus, CompressorBus, ReverbBus};

use super::mixer::{self, FLOOR_DB, TRACK_UNITY, db_value};
use super::rows::{MediaKind, TrackRow, color32, level_to_value};
use super::{GridAction, GridView, ROW_HEIGHT};
use crate::app::media::{ColorRow, Level, MediaState};
use crate::app::sound_chain::DraggedBlock;
use crate::app::{icons, instrument, style};

/// One strip's width (two rows of knobs at the top: pan and the sends).
const STRIP_WIDTH: f32 = 140.0;
/// A drum part's strip, narrower than a track's (its fader still fits: the fixed parts of
/// the fader take 100 points).
const PART_STRIP_WIDTH: f32 = 116.0;
/// A strip's width in the compact mixer (the practice view on a small screen): no meter
/// scale, and only the pan knob on top, the sends behind a button.
const COMPACT_STRIP_WIDTH: f32 = 96.0;
/// A knob row narrower than this shows the pan knob and a button for the sends.
const COMPACT_KNOBS: f32 = 110.0;
/// A fader area narrower than this has no meter scale.
const COMPACT_FADER: f32 = 100.0;
/// Height of the knob row at the top of a strip (pan, the sends and their labels).
const TOP_HEIGHT: f32 = 40.0;
/// A knob's diameter, and the distance between knob centres.
const KNOB_SIZE: f32 = 20.0;
const KNOB_SPACING: f32 = 32.0;
/// Height of the fixed block under the fader (dB, mute/solo, name, preset, color).
const BOTTOM_HEIGHT: f32 = 80.0;
/// The gain marks beside a fader, in dB. The fader's travel is logarithmic (see
/// [`fader_fraction`]), so they are not equally spaced; marks above a fader's top (a track
/// tops out at 0 dB, the master at +4.7 dB) are left out, and labels that would overlap
/// the one above are skipped.
const GAIN_MARKS: [f32; 13] = [
    9.0, 6.0, 3.0, 0.0, -3.0, -6.0, -12.0, -18.0, -24.0, -30.0, -36.0, -48.0, -60.0,
];
/// Least vertical distance between two gain labels, in points.
const LABEL_GAP: f32 = 14.0;
const METER_MARKS: [f32; 11] = [
    0.0, -6.0, -12.0, -18.0, -24.0, -30.0, -36.0, -42.0, -48.0, -54.0, -60.0,
];

/// State the mixer view keeps between frames.
#[derive(Debug, Default)]
pub(crate) struct MixerState {
    /// The decibel field being edited, if any.
    pub(super) editing_db: Option<mixer::DbEdit>,
    /// The last press on a row's volume fader (the fader's id and the time), so a second
    /// press inside the double-click window resets it to 0 dB.
    pub(super) last_fader_press: Option<(usize, f64)>,
    /// A fader whose double click was seen on its press: the reset waits for the release,
    /// after the slider's own value for it.
    pub(super) reset_fader: Option<usize>,
    /// The drum tracks whose part strips are open.
    open_parts: std::collections::BTreeSet<usize>,
    /// The compact strips (set by the view that draws them, each frame).
    pub(crate) compact: bool,
}

impl MixerState {
    /// Whether the part strips of `track` are open.
    fn parts_open(&self, track: usize) -> bool {
        self.open_parts.contains(&track)
    }

    /// A strip's width: `wide`, or the compact one.
    fn width(&self, wide: f32) -> f32 {
        if self.compact {
            COMPACT_STRIP_WIDTH.min(wide)
        } else {
            wide
        }
    }

    /// Opens or closes the part strips of `track`.
    fn toggle_parts(&mut self, track: usize) {
        if !self.open_parts.remove(&track) {
            self.open_parts.insert(track);
        }
    }
}

/// What a track's strip shows beyond its [`TrackRow`], one for each row.
#[derive(Debug, Clone, Default)]
pub(super) struct StripExtras {
    /// Its send into the compressor bus (0-127).
    pub(super) comp_send: u8,
    /// A drum kit's send into its room (0-127); `None` for other tracks.
    pub(super) room_send: Option<u8>,
    /// A drum kit's parts, which open as strips of their own.
    pub(super) parts: Vec<PartRow>,
    /// The first plugin of its chain with an editor (its block, its name).
    pub(super) plugin_editor: Option<(usize, String)>,
}

/// The mixer strips, tracks then master.
#[allow(clippy::too_many_arguments)]
pub(super) fn strips(
    ui: &mut egui::Ui,
    media: Option<&MediaState>,
    rows: &[TrackRow],
    master: MasterMix,
    buses: Buses,
    readings: &Readings,
    extras: &[StripExtras],
    view: GridView,
    state: &mut MixerState,
    actions: &mut Vec<GridAction>,
) {
    let height = ui.available_height().max(ROW_HEIGHT * 4.0);
    egui::ScrollArea::horizontal()
        .id_salt("mixer_strips")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for (index, (row, extras)) in rows.iter().zip(extras).enumerate() {
                    track_strip(
                        ui,
                        index,
                        row,
                        extras,
                        readings.tracks.get(index).copied().unwrap_or_default(),
                        height,
                        view,
                        state,
                        actions,
                    );
                    if row.drums && state.parts_open(index) {
                        for part in &extras.parts {
                            part_strip(
                                ui,
                                index,
                                row,
                                part,
                                readings
                                    .parts
                                    .get(index)
                                    .and_then(|parts| parts.get(part.part.index()))
                                    .copied()
                                    .unwrap_or_default(),
                                height,
                                state,
                                actions,
                            );
                        }
                    }
                }
                reverb_strip(ui, buses.reverb, readings.bus, height, state, actions);
                compressor_strip(
                    ui,
                    buses.compressor,
                    readings.compressor,
                    height,
                    state,
                    actions,
                );
                chorus_strip(ui, buses.chorus, readings.chorus, height, state, actions);
                // The media's strips come before the master, as their rows do.
                if let Some(media) = media {
                    let heard = view.media_heard;
                    if media.source.is_some() {
                        media_strip(
                            ui,
                            media,
                            MediaKind::Audio,
                            media.recording,
                            heard.recording,
                            height,
                            state,
                            actions,
                        );
                    }
                    if media.has_video() {
                        media_strip(
                            ui,
                            media,
                            MediaKind::Video,
                            media.video_level,
                            heard.video,
                            height,
                            state,
                            actions,
                        );
                    }
                }
                master_strip(
                    ui,
                    master,
                    readings.master,
                    height,
                    media,
                    view.song_heard,
                    state,
                    actions,
                );
                metronome_strip(ui, view.metronome, height, state, actions);
                // The input last, beside the master section (desktop only).
                if let Some(input) = view.input {
                    let monitored = view
                        .monitored
                        .and_then(|track| rows.get(track))
                        .map(|row| row.name.as_str());
                    input_strip(ui, input, monitored, height, state, actions);
                }
            });
        });
}

#[allow(clippy::too_many_arguments)]
fn track_strip(
    ui: &mut egui::Ui,
    index: usize,
    row: &TrackRow,
    extras: &StripExtras,
    level: Reading,
    height: f32,
    view: GridView,
    state: &mut MixerState,
    actions: &mut Vec<GridAction>,
) {
    let StripExtras {
        comp_send,
        room_send,
        ref plugin_editor,
        ..
    } = *extras;
    // The strip's background is the track's: clicking it selects the track, as the track's
    // row in the song grid does (the cursor moves there and the track panel shows it).
    let (rect, response) =
        ui.allocate_exact_size(vec2(state.width(STRIP_WIDTH), height), Sense::click());
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(format!("Track {}: {}", index.saturating_add(1), row.name));
        node.set_role(egui::Role::Button);
    });
    if response.clicked() {
        actions.push(GridAction::MoveCursor {
            track: index,
            measure: view.cursor_measure,
        });
    }
    // A block dragged from a chain board onto this strip goes into the track's chain.
    if let Some(drag) = response.dnd_release_payload::<DraggedBlock>() {
        actions.push(GridAction::PasteBlock {
            track: index,
            part: None,
            block: drag.block.clone(),
        });
    }
    let visuals = ui.visuals().clone();
    if index % 2 == 1 {
        ui.painter().rect_filled(rect, 0.0, visuals.faint_bg_color);
    }
    if index == view.shown_track {
        ui.painter()
            .rect_filled(rect, 3.0, visuals.selection.bg_fill.gamma_multiply(0.18));
    }
    if response.dnd_hover_payload::<DraggedBlock>().is_some() {
        ui.painter().rect_stroke(
            rect,
            3.0,
            Stroke::new(2.0, visuals.selection.stroke.color),
            egui::StrokeKind::Inside,
        );
    }
    ui.painter().line_segment(
        [rect.right_top(), rect.right_bottom()],
        Stroke::new(1.0, visuals.weak_text_color().gamma_multiply(0.3)),
    );
    let inner = rect.shrink2(vec2(8.0, 6.0));
    let (top, fader_area, bottom) = layout(inner);
    let mut strip = ui.new_child(UiBuilder::new().max_rect(inner));
    knobs(
        &mut strip,
        top,
        index,
        row.pan,
        Some((row.reverb, row.chorus, comp_send)),
        room_send,
        &row.name,
        actions,
    );
    fader(
        &mut strip,
        fader_area,
        index,
        row.volume,
        level,
        TRACK_UNITY,
        &format!("Volume {}", row.name),
        |volume, change| {
            let action = GridAction::Command {
                command: Command::SetTrackVolume {
                    track: TrackIndex::new(index),
                    volume,
                },
                merge: change != FaderChange::Fresh,
            };
            actions.push(match change {
                FaderChange::SameClick => GridAction::JoinPrevious(Box::new(action)),
                _ => action,
            });
        },
    );
    let mut db_rect = Rect::from_min_size(
        pos2(bottom.left(), bottom.top()),
        vec2(bottom.width(), 16.0),
    );
    // Keep mute and solo usable even on compact strips with a plugin editor.
    if view.monitor_available && row.stringed {
        let speaker = Rect::from_min_size(db_rect.min, vec2(20.0, 16.0));
        let painter = strip.painter().clone();
        super::rows::monitor_speaker(&mut strip, &painter, speaker, index, row, view, actions);
        db_rect.min.x = speaker.right() + 2.0;
        if db_rect.width() >= 80.0 {
            db_rect.max.x -= 22.0;
        }
    }
    mixer::db_field(
        &mut strip,
        db_rect,
        &mut state.editing_db,
        index,
        row.volume,
        TRACK_UNITY,
        false,
        &format!("Level {}", row.name),
        |volume| {
            actions.push(GridAction::Command {
                command: Command::SetTrackVolume {
                    track: TrackIndex::new(index),
                    volume,
                },
                merge: false,
            });
        },
    );
    let buttons = Rect::from_min_size(
        pos2(bottom.left(), bottom.top() + 18.0),
        vec2(bottom.width(), 20.0),
    );
    let (buttons, stomp, plugin_rect) = buttons_and_stomp(buttons, plugin_editor.is_some());
    mute_solo(&mut strip, buttons, index, row, actions);
    if let (Some((place, name)), Some(rect)) = (plugin_editor, plugin_rect)
        && strip_icon(
            &mut strip,
            rect,
            ("plugin-editor", index),
            icons::Icon::WindowRestore,
            &format!("Open the plugin editor for {}", row.name),
            "The plugin's own window (or bring it to the front): what it offers is kept \
             with the tone",
        )
    {
        actions.push(GridAction::OpenPluginEditor {
            track: index,
            place: *place,
            name: name.clone(),
        });
    }
    if strip_icon(
        &mut strip,
        stomp,
        ("stomp", index),
        icons::Icon::StompBox,
        &format!("Sound chain for {}", row.name),
        "Open this track's sound chain: its blocks, its strings and the tone",
    ) {
        actions.push(GridAction::OpenSoundChain { track: index });
    }
    let (red, green, blue) = row.color.parts();
    labels(
        &mut strip,
        bottom,
        (&row.name, &row.performer),
        &row.preset,
        Symbol::Instrument(row.instrument),
        Color32::from_rgb(red, green, blue),
        row.audible && view.song_heard,
        16.0,
    );
    if !view.song_heard
        && let Some(reason) = view.song_silence
    {
        response.clone().on_hover_text(reason);
    }
    // A drum track's kit opens beside it as part strips.
    if row.drums {
        let arrow = Rect::from_min_size(
            pos2(bottom.right() - 14.0, bottom.top() + 56.0),
            vec2(14.0, 13.0),
        );
        if parts_arrow(&mut strip, arrow, index, state.parts_open(index)) {
            state.toggle_parts(index);
        }
    }
}

/// A media source's strip (Audio or Video): the same fader, decibel field and mute/solo as
/// a track's, but its level is the song's media state, so its actions are `SetSongMedia`
/// commands, not track commands.
#[allow(clippy::too_many_arguments)]
fn media_strip(
    ui: &mut egui::Ui,
    media: &MediaState,
    kind: MediaKind,
    level: Level,
    audible: bool,
    height: f32,
    state: &mut MixerState,
    actions: &mut Vec<GridAction>,
) {
    let id = kind.id();
    let (rect, response) =
        ui.allocate_exact_size(vec2(state.width(STRIP_WIDTH), height), Sense::hover());
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(format!("{} strip", kind.label()));
        node.set_role(egui::Role::Group);
    });
    let visuals = ui.visuals().clone();
    ui.painter().line_segment(
        [rect.left_top(), rect.left_bottom()],
        Stroke::new(1.0, visuals.weak_text_color().gamma_multiply(0.3)),
    );
    let inner = rect.shrink2(vec2(8.0, 6.0));
    let (top, fader_area, bottom) = layout(inner);
    let mut strip = ui.new_child(UiBuilder::new().max_rect(inner));
    // No pan or sends: a media source runs straight into the master. The top row shows
    // its icon instead.
    let icon = Rect::from_center_size(top.center(), vec2(18.0, 18.0));
    icons::paint(
        strip.painter(),
        icon,
        visuals.weak_text_color(),
        kind.icon(),
    );
    let volume = level_to_value(level.volume);
    fader(
        &mut strip,
        fader_area,
        id,
        volume,
        Reading::estimated(0.0, 64),
        TRACK_UNITY,
        &format!("{} volume", kind.label()),
        |volume, change| {
            let mut next = media.clone();
            match kind {
                MediaKind::Audio => next.recording.volume = f32::from(volume) / 127.0,
                MediaKind::Video => next.video_level.volume = f32::from(volume) / 127.0,
            }
            let action = GridAction::SetMedia {
                state: next.to_json(),
                merge: change != FaderChange::Fresh,
            };
            actions.push(match change {
                FaderChange::SameClick => GridAction::JoinPrevious(Box::new(action)),
                _ => action,
            });
        },
    );
    let db_rect = Rect::from_min_size(
        pos2(bottom.left(), bottom.top()),
        vec2(bottom.width(), 16.0),
    );
    mixer::db_field(
        &mut strip,
        db_rect,
        &mut state.editing_db,
        id,
        volume,
        TRACK_UNITY,
        false,
        &format!("{} volume", kind.label()),
        |volume| {
            let mut next = media.clone();
            match kind {
                MediaKind::Audio => next.recording.volume = f32::from(volume) / 127.0,
                MediaKind::Video => next.video_level.volume = f32::from(volume) / 127.0,
            }
            actions.push(GridAction::SetMedia {
                state: next.to_json(),
                merge: false,
            });
        },
    );
    let buttons = Rect::from_min_size(
        pos2(bottom.left(), bottom.top() + 18.0),
        vec2(bottom.width(), 20.0),
    );
    let (buttons, _stomp, _) = buttons_and_stomp(buttons, false);
    let width = (buttons.width() - 4.0) / 2.0;
    let mute_rect = Rect::from_min_size(buttons.min, vec2(width, buttons.height()));
    let solo_rect = Rect::from_min_size(
        pos2(buttons.left() + width + 4.0, buttons.top()),
        vec2(width, buttons.height()),
    );
    let mute = strip
        .put(mute_rect, style::mute_button(level.muted))
        .on_hover_text(format!("Mute the {}", kind.label().to_lowercase()));
    strip.ctx().accesskit_node_builder(mute.id, |node| {
        node.set_label(format!("Mute {}", kind.label()));
    });
    if mute.clicked() {
        let mut next = media.clone();
        match kind {
            MediaKind::Audio => next.recording.toggle_mute(),
            MediaKind::Video => next.video_level.toggle_mute(),
        }
        actions.push(GridAction::SetMedia {
            state: next.to_json(),
            merge: false,
        });
    }
    let solo = strip
        .put(solo_rect, style::solo_button(level.soloed))
        .on_hover_text(format!(
            "Solo the {} (alone among the media sources)",
            kind.label().to_lowercase()
        ));
    strip.ctx().accesskit_node_builder(solo.id, |node| {
        node.set_label(format!("Solo {}", kind.label()));
    });
    if solo.clicked() {
        let mut next = media.clone();
        match kind {
            MediaKind::Audio => next.recording.toggle_solo(),
            MediaKind::Video => next.video_level.toggle_solo(),
        }
        actions.push(GridAction::SetMedia {
            state: next.to_json(),
            merge: false,
        });
    }
    labels(
        &mut strip,
        bottom,
        (kind.label(), ""),
        match kind {
            MediaKind::Audio => "Recording",
            MediaKind::Video => "YouTube video",
        },
        Symbol::Icon(kind.icon()),
        media
            .colors
            .get(kind.color_row())
            .map_or(visuals.selection.bg_fill, color32),
        audible,
        16.0,
    );
}

#[allow(clippy::too_many_arguments)]
fn master_strip(
    ui: &mut egui::Ui,
    master: MasterMix,
    level: Reading,
    height: f32,
    media: Option<&MediaState>,
    song_heard: bool,
    state: &mut MixerState,
    actions: &mut Vec<GridAction>,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(state.width(STRIP_WIDTH), height), Sense::hover());
    let visuals = ui.visuals().clone();
    ui.painter().line_segment(
        [rect.left_top(), rect.left_bottom()],
        Stroke::new(1.0, visuals.weak_text_color().gamma_multiply(0.3)),
    );
    let inner = rect.shrink2(vec2(8.0, 6.0));
    let (top, fader_area, bottom) = layout(inner);
    let mut strip = ui.new_child(UiBuilder::new().max_rect(inner));
    knobs(
        &mut strip,
        top,
        usize::MAX,
        master.pan,
        None,
        None,
        "Master",
        actions,
    );
    fader(
        &mut strip,
        fader_area,
        usize::MAX,
        master.volume,
        level,
        MASTER_UNITY,
        "Master volume",
        |volume, change| {
            let action = GridAction::Command {
                command: Command::SetMasterVolume { volume },
                merge: change != FaderChange::Fresh,
            };
            actions.push(match change {
                FaderChange::SameClick => GridAction::JoinPrevious(Box::new(action)),
                _ => action,
            });
        },
    );
    let db_rect = Rect::from_min_size(
        pos2(bottom.left(), bottom.top()),
        vec2(bottom.width(), 16.0),
    );
    mixer::db_field(
        &mut strip,
        db_rect,
        &mut state.editing_db,
        usize::MAX,
        master.volume,
        MASTER_UNITY,
        false,
        "Master level",
        |volume| {
            actions.push(GridAction::Command {
                command: Command::SetMasterVolume { volume },
                merge: false,
            });
        },
    );
    let buttons = Rect::from_min_size(
        pos2(bottom.left(), bottom.top() + 18.0),
        vec2(bottom.width(), 20.0),
    );
    let (buttons, stomp, _) = buttons_and_stomp(buttons, false);
    mute_solo_score(&mut strip, buttons, media, actions);
    if strip_icon(
        &mut strip,
        stomp,
        ("stomp", usize::MAX),
        icons::Icon::StompBox,
        "Sound chain for the master",
        "Open the master's sound chain (after the tracks and buses)",
    ) {
        actions.push(GridAction::OpenMasterChain);
    }
    labels(
        &mut strip,
        bottom,
        ("Master", ""),
        "All tracks",
        Symbol::Waveform,
        media
            .and_then(|media| media.colors.get(ColorRow::Master))
            .map_or(visuals.selection.bg_fill, color32),
        song_heard,
        16.0,
    );
}

/// The mixer's buses as the strips show them.
#[derive(Debug, Clone)]
pub(super) struct Buses {
    pub(super) reverb: ReverbBus,
    pub(super) compressor: CompressorBus,
    pub(super) chorus: ChorusBus,
}

/// What a bus strip asked for.
#[derive(Debug)]
enum BusChange {
    /// Open the bus's own window (what it runs and its knobs).
    Edit,
    /// Its level.
    Level { level: u8 },
    /// Its mute was clicked.
    Mute(bool),
}

/// What a bus strip shows.
struct BusStrip<'a> {
    /// Its name under the strip.
    name: &'a str,
    /// The tooltip of the button into its window.
    edit_tip: &'a str,
    /// The id of its controls (the master's is `usize::MAX`).
    id: usize,
    level: u8,
    muted: bool,
    meter: Reading,
    height: f32,
}

/// A bus's strip: the way into its window, its fader, its level field and its mute. The
/// tracks send into it after their faders; its level decides how much comes back.
fn bus_strip(
    ui: &mut egui::Ui,
    strip: BusStrip<'_>,
    state: &mut MixerState,
    changes: &mut Vec<BusChange>,
) {
    let BusStrip {
        name,
        edit_tip,
        id,
        level,
        muted,
        meter,
        height,
    } = strip;
    let (rect, _) = ui.allocate_exact_size(vec2(state.width(STRIP_WIDTH), height), Sense::hover());
    let visuals = ui.visuals().clone();
    ui.painter().line_segment(
        [rect.left_top(), rect.left_bottom()],
        Stroke::new(1.0, visuals.weak_text_color().gamma_multiply(0.3)),
    );
    let inner = rect.shrink2(vec2(8.0, 6.0));
    let (_, fader_area, bottom) = layout(inner);
    let mut strip = ui.new_child(UiBuilder::new().max_rect(inner));
    fader(
        &mut strip,
        fader_area,
        id,
        level,
        meter,
        127,
        &format!("{name} bus level"),
        |level, _| changes.push(BusChange::Level { level }),
    );
    let db_rect = Rect::from_min_size(
        pos2(bottom.left(), bottom.top()),
        vec2(bottom.width(), 16.0),
    );
    mixer::db_field(
        &mut strip,
        db_rect,
        &mut state.editing_db,
        id,
        level,
        127,
        false,
        &format!("{name} bus level"),
        |level| changes.push(BusChange::Level { level }),
    );
    let buttons = Rect::from_min_size(
        pos2(bottom.left(), bottom.top() + 18.0),
        vec2(bottom.width(), 20.0),
    );
    let (buttons, stomp, _) = buttons_and_stomp(buttons, false);
    let response = strip
        .put(buttons, style::mute_button(muted))
        .on_hover_text(if muted {
            format!(
                "The {} bus is muted: click to hear it again",
                name.to_lowercase()
            )
        } else {
            format!(
                "Mute the {} bus (its tail keeps running)",
                name.to_lowercase()
            )
        });
    strip.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(format!("Mute {} bus", name.to_lowercase()));
    });
    if response.clicked() {
        changes.push(BusChange::Mute(!muted));
    }
    if strip_icon(
        &mut strip,
        stomp,
        ("stomp", id),
        icons::Icon::StompBox,
        &format!("Sound chain for the {} bus", name.to_lowercase()),
        edit_tip,
    ) {
        changes.push(BusChange::Edit);
    }
    labels(
        &mut strip,
        bottom,
        (name, ""),
        "Mixer bus",
        Symbol::Waveform,
        visuals.selection.bg_fill,
        !muted,
        16.0,
    );
}

/// The reverb bus: the tracks send their mixer reverb amount into it, and its level (and
/// mute) decide how much of its tail goes into the mix. Its knobs are the room's.
fn reverb_strip(
    ui: &mut egui::Ui,
    bus: ReverbBus,
    meter: Reading,
    height: f32,
    state: &mut MixerState,
    actions: &mut Vec<GridAction>,
) {
    /// The id of the bus's controls (the master's is `usize::MAX`).
    const REVERB: usize = usize::MAX - 2;
    let mut changes = Vec::new();
    bus_strip(
        ui,
        BusStrip {
            name: "Reverb",
            edit_tip: "The bus's reverb: the computed one, or a room's impulse response",
            id: REVERB,
            level: bus.level,
            muted: bus.muted,
            meter,
            height,
        },
        state,
        &mut changes,
    );
    for change in changes {
        let mut bus = bus.clone();
        let action = match change {
            BusChange::Edit => GridAction::OpenReverbBus,
            BusChange::Level { level } => {
                bus.level = level;
                GridAction::ReverbBus { bus }
            }
            BusChange::Mute(muted) => {
                bus.muted = muted;
                GridAction::ReverbBus { bus }
            }
        };
        actions.push(action);
    }
}

/// The compressor bus (parallel compression): each track's Comp send feeds it, and its
/// level blends the compressed sum back in under the dry tracks.
fn compressor_strip(
    ui: &mut egui::Ui,
    bus: CompressorBus,
    meter: Reading,
    height: f32,
    state: &mut MixerState,
    actions: &mut Vec<GridAction>,
) {
    /// The id of the bus's controls (the master's is `usize::MAX`).
    const COMPRESSOR: usize = usize::MAX - 3;
    let mut changes = Vec::new();
    bus_strip(
        ui,
        BusStrip {
            name: "Comp",
            edit_tip: "The bus's compressor: a CA-76, driven hard, blended in under the tracks",
            id: COMPRESSOR,
            level: bus.level,
            muted: bus.muted,
            meter,
            height,
        },
        state,
        &mut changes,
    );
    for change in changes {
        let mut bus = bus.clone();
        let action = match change {
            BusChange::Edit => GridAction::OpenCompressorBus,
            BusChange::Level { level } => {
                bus.level = level;
                GridAction::CompressorBus { bus }
            }
            BusChange::Mute(muted) => {
                bus.muted = muted;
                GridAction::CompressorBus { bus }
            }
        };
        actions.push(action);
    }
}

/// The chorus bus: each track's Chorus knob is its send, and its level blends the chorused
/// signal back in under the dry tracks.
fn chorus_strip(
    ui: &mut egui::Ui,
    bus: ChorusBus,
    meter: Reading,
    height: f32,
    state: &mut MixerState,
    actions: &mut Vec<GridAction>,
) {
    /// The id of the bus's controls (the master's is `usize::MAX`).
    const CHORUS: usize = usize::MAX - 4;
    let mut changes = Vec::new();
    bus_strip(
        ui,
        BusStrip {
            name: "Chorus",
            edit_tip: "The bus's chorus: a slow, wide drift every track's Chorus knob sends into",
            id: CHORUS,
            level: bus.level,
            muted: bus.muted,
            meter,
            height,
        },
        state,
        &mut changes,
    );
    for change in changes {
        let mut bus = bus.clone();
        let action = match change {
            BusChange::Edit => GridAction::OpenChorusBus,
            BusChange::Level { level } => {
                bus.level = level;
                GridAction::ChorusBus { bus }
            }
            BusChange::Mute(muted) => {
                bus.muted = muted;
                GridAction::ChorusBus { bus }
            }
        };
        actions.push(action);
    }
}

/// One part of a drum kit as its strip shows it.
#[derive(Debug, Clone)]
pub(super) struct PartRow {
    pub(super) part: DrumPart,
    /// Its mixing level (0-127, 127 unity).
    pub(super) level: u8,
    /// Its pan inside the kit (0 left, 64 centre, 127 right).
    pub(super) pan: u8,
    /// Its send into the kit's one short room (0-127, 0: dry).
    pub(super) room: u8,
    pub(super) muted: bool,
    pub(super) soloed: bool,
    /// Whether anything in the kit is soloed: then only the soloed parts play.
    pub(super) any_soloed: bool,
}

impl PartRow {
    /// Whether the part is heard: not muted, and soloed if anything is soloed.
    fn audible(&self) -> bool {
        !self.muted && (!self.any_soloed || self.soloed)
    }
}

/// A light wash of `color` for the strips of a drum kit's parts: its color raised toward
/// white, laid over the dark mixer at a low opacity, so the parts read as one group.
fn part_wash(color: Color32) -> Color32 {
    let lift = |channel: u8| -> u8 {
        let channel = u16::from(channel);
        u8::try_from((channel * 7 + 255 * 3) / 10).unwrap_or(255)
    };
    Color32::from_rgba_unmultiplied(lift(color.r()), lift(color.g()), lift(color.b()), 72)
}

/// A drum part's strip: its pan, meter, fader, mute, solo and the way into its sound
/// chain.
#[allow(clippy::too_many_arguments)]
fn part_strip(
    ui: &mut egui::Ui,
    track: usize,
    row: &TrackRow,
    part: &PartRow,
    level: Reading,
    height: f32,
    state: &mut MixerState,
    actions: &mut Vec<GridAction>,
) {
    let id = part_id(track, part.part);
    let (rect, response) =
        ui.allocate_exact_size(vec2(state.width(PART_STRIP_WIDTH), height), Sense::hover());
    // A block dragged from a chain board onto this part's strip goes into its chain.
    if let Some(drag) = response.dnd_release_payload::<DraggedBlock>() {
        actions.push(GridAction::PasteBlock {
            track,
            part: Some(part.part),
            block: drag.block.clone(),
        });
    }
    let visuals = ui.visuals().clone();
    ui.painter()
        .rect_filled(rect, 0.0, visuals.faint_bg_color.gamma_multiply(0.7));
    // The kit's parts share a light wash of the drum track's color, so they read as one
    // group beside its strip.
    let (red, green, blue) = row.color.parts();
    ui.painter()
        .rect_filled(rect, 0.0, part_wash(Color32::from_rgb(red, green, blue)));
    if response.dnd_hover_payload::<DraggedBlock>().is_some() {
        ui.painter().rect_stroke(
            rect,
            3.0,
            Stroke::new(2.0, visuals.selection.stroke.color),
            egui::StrokeKind::Inside,
        );
    }
    ui.painter().line_segment(
        [rect.left_top(), rect.left_bottom()],
        Stroke::new(1.0, visuals.weak_text_color().gamma_multiply(0.3)),
    );
    ui.painter().line_segment(
        [rect.right_top(), rect.right_bottom()],
        Stroke::new(1.0, visuals.weak_text_color().gamma_multiply(0.3)),
    );
    let inner = rect.shrink2(vec2(8.0, 6.0));
    let (top, fader_area, bottom) = layout(inner);
    let mut strip = ui.new_child(UiBuilder::new().max_rect(inner));
    // The part's pan and its Room send (into the kit's one short room), where a track has
    // its knobs (their names are in the labels below).
    let knob_y = top.top() + KNOB_SIZE / 2.0 + 2.0;
    let pan_rect = Rect::from_center_size(
        pos2(top.center().x - 18.0, knob_y),
        vec2(KNOB_SIZE, KNOB_SIZE),
    );
    let room_rect = Rect::from_center_size(
        pos2(top.center().x + 18.0, knob_y),
        vec2(KNOB_SIZE, KNOB_SIZE),
    );
    let knob = mixer::pan_knob(
        &mut strip,
        pan_rect,
        part.pan,
        id,
        &format!("Pan {}", part.part.label()),
    );
    let room_knob = mixer::send_knob(
        &mut strip,
        room_rect,
        part.room,
        ("room", id),
        &format!("Room {}", part.part.label()),
        "Room send",
        0,
    );
    for (rect, name) in [(pan_rect, "Pan"), (room_rect, "Room")] {
        strip.painter().text(
            pos2(rect.center().x, rect.bottom() + 2.0),
            Align2::CENTER_TOP,
            name,
            FontId::proportional(8.0),
            visuals.weak_text_color(),
        );
    }
    if knob.boundary || room_knob.boundary {
        actions.push(GridAction::BreakMerge);
    }
    if let Some((pan, merge)) = knob.change {
        actions.push(GridAction::DrumPart {
            track,
            part: part.part,
            level: part.level,
            pan,
            room: part.room,
            muted: part.muted,
            soloed: part.soloed,
            merge,
        });
    }
    if let Some((room, merge)) = room_knob.change {
        actions.push(GridAction::DrumPart {
            track,
            part: part.part,
            level: part.level,
            pan: part.pan,
            room,
            muted: part.muted,
            soloed: part.soloed,
            merge,
        });
    }

    fader(
        &mut strip,
        fader_area,
        id,
        part.level,
        level,
        127,
        &format!("{} level", part.part.label()),
        |level, change| {
            let action = GridAction::DrumPart {
                track,
                part: part.part,
                level,
                pan: part.pan,
                room: part.room,
                muted: part.muted,
                soloed: part.soloed,
                merge: change != FaderChange::Fresh,
            };
            actions.push(match change {
                FaderChange::SameClick => GridAction::JoinPrevious(Box::new(action)),
                _ => action,
            });
        },
    );
    let db_rect = Rect::from_min_size(
        pos2(bottom.left(), bottom.top()),
        vec2(bottom.width(), 16.0),
    );
    mixer::db_field(
        &mut strip,
        db_rect,
        &mut state.editing_db,
        id,
        part.level,
        127,
        false,
        &format!("{} level", part.part.label()),
        |level| {
            actions.push(GridAction::DrumPart {
                track,
                part: part.part,
                level,
                pan: part.pan,
                room: part.room,
                muted: part.muted,
                soloed: part.soloed,
                merge: false,
            });
        },
    );
    let buttons = Rect::from_min_size(
        pos2(bottom.left(), bottom.top() + 18.0),
        vec2(bottom.width(), 20.0),
    );
    let (buttons, stomp, _) = buttons_and_stomp(buttons, false);
    part_mute_solo(&mut strip, buttons, track, part, actions);
    if strip_icon(
        &mut strip,
        stomp,
        ("stomp", id),
        icons::Icon::StompBox,
        &format!(
            "Sound chain for the {} part",
            part.part.label().to_lowercase()
        ),
        "Open this part's sound chain: its blocks, before the kit's",
    ) {
        actions.push(GridAction::OpenSoundChainPart {
            track,
            part: part.part,
        });
    }
    let (red, green, blue) = row.color.parts();
    labels(
        &mut strip,
        bottom,
        (part.part.label(), ""),
        "Drum part",
        Symbol::Waveform,
        Color32::from_rgb(red, green, blue),
        part.audible(),
        16.0,
    );
}

/// A stable control id for a drum part (away from the tracks', buses' and master's).
fn part_id(track: usize, part: DrumPart) -> usize {
    usize::MAX.saturating_sub(128 + track.saturating_mul(8) + part.index())
}

/// The mute and solo of one part of a drum kit.
fn part_mute_solo(
    ui: &mut egui::Ui,
    rect: Rect,
    track: usize,
    part: &PartRow,
    actions: &mut Vec<GridAction>,
) {
    let width = (rect.width() - 4.0) / 2.0;
    let mute_rect = Rect::from_min_size(rect.min, vec2(width, rect.height()));
    let solo_rect = Rect::from_min_size(
        pos2(rect.left() + width + 4.0, rect.top()),
        vec2(width, rect.height()),
    );
    let mute = ui.put(mute_rect, style::mute_button(part.muted));
    ui.ctx().accesskit_node_builder(mute.id, |node| {
        node.set_label(format!("Mute {}", part.part.label()));
    });
    if mute.on_hover_text("Mute this part of the kit").clicked() {
        actions.push(GridAction::DrumPart {
            track,
            part: part.part,
            level: part.level,
            pan: part.pan,
            room: part.room,
            muted: !part.muted,
            soloed: part.soloed,
            merge: false,
        });
    }
    let solo = ui.put(solo_rect, style::solo_button(part.soloed));
    ui.ctx().accesskit_node_builder(solo.id, |node| {
        node.set_label(format!("Solo {}", part.part.label()));
    });
    if solo.on_hover_text("Solo this part of the kit").clicked() {
        actions.push(GridAction::DrumPart {
            track,
            part: part.part,
            level: part.level,
            pan: part.pan,
            room: part.room,
            muted: part.muted,
            soloed: !part.soloed,
            merge: false,
        });
    }
}

/// What the Mixer's Input strip shows (M28): the input monitored through a track's chain.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct InputView {
    /// An input is chosen in Audio I/O.
    pub(super) configured: bool,
    /// The strip's mute: the input is closed.
    pub(super) muted: bool,
    /// The input's peak (0 to 1), before the trim.
    pub(super) peak: f32,
    /// Gain before the chain, in dB.
    pub(super) trim_db: f32,
    /// The monitor's linear output gain, 0 to 4.
    pub(super) level: f32,
    /// The monitor's latency, once it plays.
    pub(super) latency: Option<LatencyView>,
    /// The input is lost or refused.
    pub(super) waiting: bool,
}

/// The monitor's latency, in milliseconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct LatencyView {
    pub(super) total_ms: f32,
    pub(super) input_ms: f32,
    pub(super) plugins_ms: f32,
}

/// The trim knob's value (0 to 127, 64 is 0 dB) for `db`.
fn trim_value(db: f32) -> u8 {
    (db / 0.375 + 64.0).round().clamp(0.0, 127.0) as u8
}

/// The trim in dB for the knob's `value`.
fn trim_db(value: u8) -> f32 {
    (f32::from(value) - 64.0) * 0.375
}

const MONITOR_UNITY: u8 = 64;

// Match the mixer's squared amplitude curve while storing linear gain in settings.
fn monitor_gain(value: u8) -> f32 {
    if value == 127 {
        return 4.0;
    }
    (f32::from(value) / f32::from(MONITOR_UNITY)).powi(2)
}

fn monitor_value(gain: f32) -> u8 {
    (gain.clamp(0.0, 4.0).sqrt() * f32::from(MONITOR_UNITY))
        .round()
        .min(127.0) as u8
}

/// The Input strip: trim and latency on top, the monitor level's fader beside the input's
/// meter, mute, and which track's chain it plays through.
fn input_strip(
    ui: &mut egui::Ui,
    input: InputView,
    monitored: Option<&str>,
    height: f32,
    state: &mut MixerState,
    actions: &mut Vec<GridAction>,
) {
    /// The id of the input's controls, past the other fixed strips' (master, metronome,
    /// buses, media rows: `usize::MAX` down to `usize::MAX - 6`).
    const INPUT: usize = usize::MAX - 7;
    let (rect, _) = ui.allocate_exact_size(vec2(state.width(STRIP_WIDTH), height), Sense::hover());
    let visuals = ui.visuals().clone();
    ui.painter().line_segment(
        [rect.left_top(), rect.left_bottom()],
        Stroke::new(1.0, visuals.weak_text_color().gamma_multiply(0.3)),
    );
    let inner = rect.shrink2(vec2(8.0, 6.0));
    let (top, fader_area, bottom) = layout(inner);
    let mut strip = ui.new_child(UiBuilder::new().max_rect(inner));
    // Trim, with its value and the latency beside it.
    let knob_rect = Rect::from_min_size(
        pos2(top.left() + 4.0, top.top() + 2.0),
        vec2(KNOB_SIZE, KNOB_SIZE),
    );
    let knob = mixer::knob(
        &mut strip,
        knob_rect,
        trim_value(input.trim_db),
        ("input_trim", INPUT),
        "Input trim",
        &format!(
            "Trim {:+.1} dB before the sound chain — drag up or down (double-click: 0 dB)",
            input.trim_db
        ),
        64,
        false,
    );
    if let Some((value, _)) = knob.change {
        actions.push(GridAction::InputTrim(trim_db(value)));
    }
    let painter = strip.painter().clone();
    let text_left = knob_rect.right() + 8.0;
    painter.text(
        pos2(text_left, knob_rect.top()),
        Align2::LEFT_TOP,
        format!("Trim {:+.1} dB", input.trim_db),
        FontId::proportional(10.0),
        visuals.text_color(),
    );
    let latency_text = input.latency.map_or_else(
        || "Latency —".to_owned(),
        |latency| format!("Latency {:.0} ms", latency.total_ms),
    );
    let latency_rect = Rect::from_min_size(
        pos2(text_left, knob_rect.top() + 14.0),
        vec2((top.right() - text_left).max(1.0), 14.0),
    );
    painter.text(
        latency_rect.left_top(),
        Align2::LEFT_TOP,
        latency_text,
        FontId::proportional(10.0),
        visuals.weak_text_color(),
    );
    let tip = match input.latency {
        Some(latency) => format!(
            "Estimated monitor latency: {:.1} ms\nInput device {:.1} ms, plugins {:.1} ms, \
             the rest buffering and output.\nOnly active external plugins report chain delay. Built-in effects can change the attack.",
            latency.total_ms, latency.input_ms, latency.plugins_ms
        ),
        None => "Shown while a track is monitored".to_owned(),
    };
    strip
        .interact(
            latency_rect,
            strip.scope_id().with("input_latency"),
            Sense::hover(),
        )
        .on_hover_text(tip);
    // The monitor's level, beside the input's meter.
    let level = monitor_value(input.level);
    fader(
        &mut strip,
        fader_area,
        INPUT,
        level,
        Reading::estimated(input.peak, 64),
        MONITOR_UNITY,
        "Monitor level",
        |value, _| actions.push(GridAction::MonitorLevel(monitor_gain(value))),
    );
    let db_rect = Rect::from_min_size(
        pos2(bottom.left(), bottom.top()),
        vec2(bottom.width(), 16.0),
    );
    mixer::db_field(
        &mut strip,
        db_rect,
        &mut state.editing_db,
        INPUT,
        level,
        MONITOR_UNITY,
        false,
        "Monitor level",
        |value| actions.push(GridAction::MonitorLevel(monitor_gain(value))),
    );
    // As wide as the other strips' mute (their buttons row less the stomp box, halved).
    let buttons = Rect::from_min_size(
        pos2(bottom.left(), bottom.top() + 18.0),
        vec2(bottom.width(), 20.0),
    );
    let (buttons, _, _) = buttons_and_stomp(buttons, false);
    let mute = Rect::from_min_size(
        buttons.min,
        vec2((buttons.width() - 4.0) / 2.0, buttons.height()),
    );
    if strip
        .put(mute, style::mute_button(input.muted))
        .on_hover_text(if input.muted {
            "The input is closed: the tuner and the monitor hear nothing. Click to open it"
        } else {
            "Mute the input: closes it for the tuner and the monitor"
        })
        .clicked()
    {
        actions.push(GridAction::InputMute(!input.muted));
    }
    let preset = if !input.configured {
        "No input in Audio I/O".to_owned()
    } else if input.waiting {
        "Waiting for the input".to_owned()
    } else {
        monitored.map_or_else(
            || "No track monitored".to_owned(),
            |name| format!("Through {name}"),
        )
    };
    labels(
        &mut strip,
        bottom,
        ("Input", ""),
        &preset,
        Symbol::Icon(icons::Icon::Speaker),
        visuals.selection.bg_fill,
        input.configured && !input.muted,
        0.0,
    );
}

/// The metronome's own strip: only its click volume, on a fader like the tracks' (the
/// switch stays in the toolbar). Full volume is the click as loud as it comes.
fn metronome_strip(
    ui: &mut egui::Ui,
    (volume, level): (f32, f32),
    height: f32,
    state: &mut MixerState,
    actions: &mut Vec<GridAction>,
) {
    /// The id of the metronome's controls (the master's is `usize::MAX`).
    const METRONOME: usize = usize::MAX - 1;
    let (rect, _) = ui.allocate_exact_size(vec2(state.width(STRIP_WIDTH), height), Sense::hover());
    let visuals = ui.visuals().clone();
    ui.painter().line_segment(
        [rect.left_top(), rect.left_bottom()],
        Stroke::new(1.0, visuals.weak_text_color().gamma_multiply(0.3)),
    );
    let inner = rect.shrink2(vec2(8.0, 6.0));
    let (_, fader_area, bottom) = layout(inner);
    let mut strip = ui.new_child(UiBuilder::new().max_rect(inner));
    let value = (volume.clamp(0.0, 1.0) * 127.0).round();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let value = value as u8;
    let set = |value: u8| f32::from(value) / 127.0;
    fader(
        &mut strip,
        fader_area,
        METRONOME,
        value,
        Reading::estimated(level, 64),
        127,
        "Metronome volume",
        |value, _| actions.push(GridAction::SetMetronomeVolume(set(value))),
    );
    let db_rect = Rect::from_min_size(
        pos2(bottom.left(), bottom.top()),
        vec2(bottom.width(), 16.0),
    );
    mixer::db_field(
        &mut strip,
        db_rect,
        &mut state.editing_db,
        METRONOME,
        value,
        127,
        false,
        "Metronome level",
        |value| actions.push(GridAction::SetMetronomeVolume(set(value))),
    );
    labels(
        &mut strip,
        bottom,
        ("Metronome", ""),
        "Click volume",
        Symbol::Metronome,
        visuals.selection.bg_fill,
        true,
        0.0,
    );
}

/// The top rows, fader area and fixed bottom block of a strip. A track has two knob rows;
/// the other strips one.
fn layout(inner: Rect) -> (Rect, Rect, Rect) {
    let top = Rect::from_min_size(inner.min, vec2(inner.width(), TOP_HEIGHT));
    let bottom = Rect::from_min_max(
        pos2(inner.left(), inner.bottom() - BOTTOM_HEIGHT),
        inner.max,
    );
    let fader_top = (top.bottom() + 6.0).min(bottom.top());
    let fader = Rect::from_min_max(
        pos2(inner.left(), fader_top),
        pos2(inner.right(), (bottom.top() - 6.0).max(fader_top)),
    );
    (top, fader, bottom)
}

/// The mute/solo row, the sound chain's stomp box at its right, and (when the track has a
/// plugin) its editor's window icon beside the stomp box.
fn buttons_and_stomp(row: Rect, plugin: bool) -> (Rect, Rect, Option<Rect>) {
    let stomp = Rect::from_min_size(pos2(row.right() - 20.0, row.top()), vec2(20.0, 20.0));
    let (buttons_right, plugin_rect) = if plugin {
        let editor = Rect::from_min_size(pos2(stomp.left() - 22.0, row.top()), vec2(20.0, 20.0));
        (editor.left() - 4.0, Some(editor))
    } else {
        (stomp.left() - 4.0, None)
    };
    let buttons = Rect::from_min_max(row.min, pos2(buttons_right.max(row.left()), row.bottom()));
    (buttons, stomp, plugin_rect)
}

/// A small icon button in a strip (the stomp box, the plugin editor's window). True when
/// clicked.
fn strip_icon(
    ui: &mut egui::Ui,
    rect: Rect,
    id: (&'static str, usize),
    icon: icons::Icon,
    label: &str,
    tip: &str,
) -> bool {
    let response = ui.interact(rect, ui.scope_id().with(id), Sense::click());
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(label);
        node.set_role(egui::Role::Button);
    });
    let visuals = ui.style().interact(&response);
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 4.0, visuals.weak_bg_fill);
    }
    icons::paint(
        ui.painter(),
        rect.shrink(1.0),
        visuals.fg_stroke.color,
        icon,
    );
    response.on_hover_text(tip).clicked()
}

/// The ▸/◂ arrow that opens or closes a drum track's part strips. True when clicked.
fn parts_arrow(ui: &mut egui::Ui, rect: Rect, track: usize, open: bool) -> bool {
    let response = ui.interact(rect, ui.scope_id().with(("parts", track)), Sense::click());
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(if open {
            "Hide the drum parts"
        } else {
            "Show the drum parts"
        });
        node.set_role(egui::Role::Button);
    });
    let visuals = ui.style().interact(&response);
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 2.0, visuals.weak_bg_fill);
    }
    let center = rect.center();
    let half = 3.5;
    let points = if open {
        vec![
            pos2(center.x + half, center.y - half),
            pos2(center.x + half, center.y + half),
            pos2(center.x - half, center.y),
        ]
    } else {
        vec![
            pos2(center.x - half, center.y - half),
            pos2(center.x - half, center.y + half),
            pos2(center.x + half, center.y),
        ]
    };
    ui.painter().add(egui::Shape::convex_polygon(
        points,
        visuals.fg_stroke.color,
        Stroke::NONE,
    ));
    response
        .on_hover_text(if open {
            "Hide this drum track's parts"
        } else {
            "Show this drum track's parts (kick, snare, hi-hat, toms, cymbals, percussion)"
        })
        .clicked()
}

/// pan). Each knob has a small caption underneath.
#[allow(clippy::too_many_arguments)]
fn knobs(
    ui: &mut egui::Ui,
    area: Rect,
    index: usize,
    pan: u8,
    sends: Option<(u8, u8, u8)>,
    room: Option<u8>,
    name: &str,
    actions: &mut Vec<GridAction>,
) {
    // Too narrow for the sends: the pan knob, and a button that shows the whole row.
    if sends.is_some() && area.width() < COMPACT_KNOBS {
        compact_knobs(ui, area, index, pan, sends, room, name, actions);
        return;
    }
    let knob_y = area.top() + KNOB_SIZE / 2.0 + 2.0;
    let at = |dx: f32| {
        Rect::from_center_size(
            pos2(area.center().x + dx, knob_y),
            vec2(KNOB_SIZE, KNOB_SIZE),
        )
    };
    let caption = |ui: &egui::Ui, rect: Rect, text: &str| {
        ui.painter().text(
            pos2(rect.center().x, rect.bottom() + 2.0),
            Align2::CENTER_TOP,
            text,
            FontId::proportional(8.0),
            ui.visuals().weak_text_color(),
        );
    };
    // Four knobs side by side (pan, reverb, chorus, comp), or five for a drum kit (its own
    // Room send beside them); the captions fit under them.
    let step = match (sends.is_some(), room.is_some()) {
        (true, true) => 24.5,
        (true, false) => 30.0,
        _ => KNOB_SPACING,
    };
    let pan_rect = match (sends.is_some(), room.is_some()) {
        (true, true) => at(-2.0 * step),
        (true, false) => at(-1.5 * step),
        _ => at(0.0),
    };
    let knob = mixer::pan_knob(ui, pan_rect, pan, index, &format!("Pan {name}"));
    caption(ui, pan_rect, "Pan");
    if knob.boundary {
        actions.push(GridAction::BreakMerge);
    }
    if let Some((pan, merge)) = knob.change {
        if index == usize::MAX {
            actions.push(GridAction::Command {
                command: Command::SetMasterPan { pan },
                merge,
            });
        } else {
            actions.push(GridAction::Command {
                command: Command::SetTrackPan {
                    track: TrackIndex::new(index),
                    pan,
                },
                merge,
            });
        }
    }
    let Some((reverb, chorus, comp)) = sends else {
        return;
    };
    let track = TrackIndex::new(index);
    if let Some(room) = room {
        let room_rect = at(-step);
        let knob = mixer::send_knob(
            ui,
            room_rect,
            room,
            ("room", index),
            &format!("Room {name}"),
            "Send the whole kit into its room (the parts' Room knobs are beside this)",
            0,
        );
        caption(ui, room_rect, "Room");
        if knob.boundary {
            actions.push(GridAction::BreakMerge);
        }
        if let Some((value, _)) = knob.change {
            actions.push(GridAction::DrumRoomSend {
                track: index,
                value,
            });
        }
    }
    let reverb_rect = if room.is_some() {
        at(0.0)
    } else {
        at(-0.5 * step)
    };
    let knob = mixer::send_knob(
        ui,
        reverb_rect,
        reverb,
        ("reverb", index),
        &format!("Reverb {name}"),
        "Reverb send (into the reverb bus, whatever plays the track)",
        0,
    );
    caption(
        ui,
        reverb_rect,
        if room.is_some() { "Rev" } else { "Reverb" },
    );
    if knob.boundary {
        actions.push(GridAction::BreakMerge);
    }
    if let Some((reverb, merge)) = knob.change {
        actions.push(GridAction::Command {
            command: Command::SetTrackReverb { track, reverb },
            merge,
        });
    }
    let chorus_rect = if room.is_some() {
        at(1.0 * step)
    } else {
        at(0.5 * step)
    };
    let knob = mixer::send_knob(
        ui,
        chorus_rect,
        chorus,
        ("chorus", index),
        &format!("Chorus {name}"),
        "Chorus send (into the shared chorus bus)",
        0,
    );
    caption(
        ui,
        chorus_rect,
        if room.is_some() { "Cho" } else { "Chorus" },
    );
    if knob.boundary {
        actions.push(GridAction::BreakMerge);
    }
    if let Some((chorus, merge)) = knob.change {
        actions.push(GridAction::Command {
            command: Command::SetTrackChorus { track, chorus },
            merge,
        });
    }
    // The send into the mixer's compressor bus (parallel compression): it is the song's,
    // kept in its notes, so it is no undoable command.
    let comp_rect = if room.is_some() {
        at(2.0 * step)
    } else {
        at(1.5 * step)
    };
    let knob = mixer::send_knob(
        ui,
        comp_rect,
        comp,
        ("comp", index),
        &format!("Comp {name}"),
        "Send into the compressor bus (parallel compression)",
        0,
    );
    caption(ui, comp_rect, "Comp");
    if let Some((comp, _)) = knob.change {
        actions.push(GridAction::CompSend {
            track: index,
            value: comp,
        });
    }
}

/// [`knobs`] in a narrow strip: the pan knob, and a button whose popup holds the whole row
/// (pan and the sends).
#[allow(clippy::too_many_arguments)]
fn compact_knobs(
    ui: &mut egui::Ui,
    area: Rect,
    index: usize,
    pan: u8,
    sends: Option<(u8, u8, u8)>,
    room: Option<u8>,
    name: &str,
    actions: &mut Vec<GridAction>,
) {
    let half = Rect::from_min_max(area.min, pos2(area.center().x, area.bottom()));
    knobs(ui, half, index, pan, None, None, name, actions);
    let button = Rect::from_center_size(
        pos2(
            area.right() - KNOB_SIZE / 2.0 - 4.0,
            area.top() + KNOB_SIZE / 2.0 + 2.0,
        ),
        vec2(KNOB_SIZE + 4.0, KNOB_SIZE),
    );
    let response = ui.interact(button, ui.scope_id().with(("sends", index)), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Sends {name}"))
    });
    let response = response.on_hover_text("The sends: reverb, chorus and comp (a kit's room)");
    let visuals = ui.style().interact(&response);
    ui.painter().rect_filled(button, 4.0, visuals.weak_bg_fill);
    icons::paint(
        ui.painter(),
        button.shrink(3.0),
        visuals.fg_stroke.color,
        icons::Icon::Mixer,
    );
    ui.painter().text(
        pos2(button.center().x, button.bottom() + 2.0),
        Align2::CENTER_TOP,
        "Sends",
        FontId::proportional(8.0),
        ui.visuals().weak_text_color(),
    );
    egui::Popup::menu(&response).show(|ui| {
        let width = if room.is_some() { 132.0 } else { 124.0 };
        let (row, _) = ui.allocate_exact_size(vec2(width, TOP_HEIGHT), Sense::hover());
        knobs(ui, row, index, pan, sends, room, name, actions);
    });
}

/// How a fader's value change continues the undo history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FaderChange {
    /// A new undo step: a click, a key, or the first frame of a drag.
    Fresh,
    /// Continues the drag it belongs to, so a whole drag is one undo step.
    Dragging,
    /// Completes the click whose press began it: a double click's reset is one undo step.
    SameClick,
}

/// A strip's fader, with a double click resetting it to `unity` (its 0 dB).
#[allow(clippy::too_many_arguments)]
fn fader(
    ui: &mut egui::Ui,
    area: Rect,
    index: usize,
    value: u8,
    level: Reading,
    unity: u8,
    label: &str,
    mut on_change: impl FnMut(u8, FaderChange),
) {
    let gain_scale = Rect::from_min_size(pos2(area.left(), area.top()), vec2(28.0, area.height()));
    let fader_rect = Rect::from_min_size(
        pos2(area.left() + 30.0, area.top()),
        vec2(30.0, area.height()),
    );
    let meter = Rect::from_min_size(
        pos2(area.left() + 64.0, area.top()),
        vec2(14.0, area.height()),
    );
    let meter_scale = Rect::from_min_size(
        pos2(area.left() + 80.0, area.top()),
        vec2(28.0, area.height()),
    );
    let response = ui.interact(
        fader_rect.expand2(vec2(7.0, 0.0)),
        ui.scope_id().with(("fader", index)),
        Sense::click_and_drag(),
    );
    response.widget_info(|| egui::WidgetInfo::slider(true, f64::from(value), label));
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(label);
        node.set_role(egui::Role::Slider);
        node.set_min_numeric_value(0.0);
        node.set_max_numeric_value(127.0);
        node.set_numeric_value(f64::from(value));
    });
    let response = response.on_hover_text(format!(
        "{label}: {} (volume {value}; double-click: 0 dB)",
        mixer::db_text(value, unity)
    ));
    if response.clicked() {
        response.request_focus();
    }
    let mut new = value;
    if let Some(pointer) = response.interact_pointer_pos()
        && (response.clicked() || response.dragged())
    {
        let fraction = ((area.bottom() - pointer.y) / area.height()).clamp(0.0, 1.0);
        let candidate = volume_at_fraction(fraction);
        if candidate != value {
            let change = if response.dragged() && !response.drag_started() {
                FaderChange::Dragging
            } else {
                FaderChange::Fresh
            };
            on_change(candidate, change);
        }
        new = candidate;
    }
    // A double click resets the fader to 0 dB, as the grid's rows do. It completes the click
    // whose press began it, so the whole double click is one undo step. A third click is
    // egui's triple click of the same gesture (a click just before the pair counts too), and
    // resets the same.
    if response.double_clicked() || response.triple_clicked() {
        on_change(unity, FaderChange::SameClick);
        new = unity;
    }
    if response.has_focus() {
        let step = if ui.input(|input| input.modifiers.shift) {
            10
        } else {
            1
        };
        let mut keyboard = value;
        let mut moved = false;
        if ui.input(|input| input.key_pressed(egui::Key::ArrowUp)) {
            keyboard = value.saturating_add(step);
            moved = true;
        } else if ui.input(|input| input.key_pressed(egui::Key::ArrowDown)) {
            keyboard = value.saturating_sub(step);
            moved = true;
        } else if ui.input(|input| input.key_pressed(egui::Key::PageUp)) {
            keyboard = value.saturating_add(16);
            moved = true;
        } else if ui.input(|input| input.key_pressed(egui::Key::PageDown)) {
            keyboard = value.saturating_sub(16);
            moved = true;
        } else if ui.input(|input| input.key_pressed(egui::Key::Home)) {
            keyboard = 0;
            moved = true;
        } else if ui.input(|input| input.key_pressed(egui::Key::End)) {
            keyboard = 127;
            moved = true;
        }
        if moved && keyboard != value {
            on_change(keyboard.min(127), FaderChange::Fresh);
            new = keyboard.min(127);
        }
    }
    let visuals = ui.visuals();
    let rail = Rect::from_center_size(
        pos2(fader_rect.center().x, area.center().y),
        vec2(2.0, area.height()),
    );
    ui.painter()
        .rect_filled(rail, 0.0, visuals.weak_text_color().gamma_multiply(0.6));
    let handle_y = area.bottom() - area.height() * fader_fraction(new);
    let handle = Rect::from_center_size(pos2(rail.center().x, handle_y), vec2(22.0, 12.0));
    ui.painter()
        .rect_filled(handle, 2.0, Color32::from_rgb(0xE8, 0xE8, 0xE8));
    let outline = if response.has_focus() {
        Stroke::new(1.5, visuals.selection.bg_fill)
    } else {
        Stroke::new(1.0, visuals.weak_text_color())
    };
    ui.painter()
        .rect_stroke(handle, 2.0, outline, egui::StrokeKind::Inside);
    ui.painter().line_segment(
        [
            pos2(handle.left() + 6.0, handle.center().y),
            pos2(handle.right() - 6.0, handle.center().y),
        ],
        Stroke::new(1.0, Color32::from_rgb(0x30, 0x30, 0x30)),
    );
    paint_gain_scale(ui, gain_scale, area, unity);
    if area.width() >= COMPACT_FADER {
        paint_meter_scale(ui, meter_scale, area);
    }
    paint_meter(ui, meter, level);
    let meter_response = ui.interact(meter, ui.scope_id().with(("meter", index)), Sense::hover());
    meter_response.on_hover_text(if level.measured {
        "Output level, left and right: the bar holds a peak briefly, the line shows the \
         highest of the last 1.5 s"
    } else {
        "Estimated output level, left and right (from the notes: the built-in synthesizer \
         measures the real one)"
    });
}

/// A green/yellow/red level segment. `fill` is 0 (bottom) to 1 (top).
fn paint_segment(ui: &egui::Ui, rect: Rect, fill: f32) {
    let visuals = ui.visuals();
    ui.painter()
        .rect_filled(rect, 2.0, visuals.extreme_bg_color);
    let fill = fill.clamp(0.0, 1.0);
    if fill <= 0.0 {
        return;
    }
    let filled = Rect::from_min_max(
        pos2(rect.left(), rect.bottom() - rect.height() * fill),
        rect.max,
    );
    let color = if fill > 0.9 {
        Color32::from_rgb(0xF2, 0x55, 0x4D)
    } else if fill > 0.72 {
        Color32::from_rgb(0xFD, 0xD8, 0x35)
    } else {
        Color32::from_rgb(0x43, 0xA0, 0x47)
    };
    ui.painter().rect_filled(filled, 1.0, color);
}

/// What one strip's meter shows: left and right bars with their peak marks, measured by
/// the built-in synthesizer or estimated from the notes.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Reading {
    pub(crate) level: gscore_audio::Level,
    pub(crate) measured: bool,
}

impl Reading {
    /// A measured level.
    pub(crate) fn measured(level: gscore_audio::Level) -> Self {
        Reading {
            level,
            measured: true,
        }
    }

    /// An estimate of one level (0 to 1), split into left and right by `pan`.
    pub(super) fn estimated(level: f32, pan: u8) -> Self {
        let balance = f32::from(pan.min(127)) / 127.0;
        let (left, right) = (level * (1.0 - balance).sqrt(), level * balance.sqrt());
        Reading {
            level: gscore_audio::Level {
                left,
                right,
                mark_left: left,
                mark_right: right,
            },
            measured: false,
        }
    }

    /// The louder bar (for the song grid's activity bars).
    pub(super) fn bar(&self) -> f32 {
        self.level.left.max(self.level.right)
    }
}

/// Every strip's reading: the tracks (by index), the reverb and compressor buses and the
/// master.
#[derive(Debug, Clone, Default)]
pub(super) struct Readings {
    pub(super) tracks: Vec<Reading>,
    /// Each track's drum parts, by track and then part (empty for a melodic track).
    pub(super) parts: Vec<Vec<Reading>>,
    pub(super) bus: Reading,
    pub(super) compressor: Reading,
    pub(super) chorus: Reading,
    pub(super) master: Reading,
}

/// Left and right meter segments, each with its peak mark (a line, when it stands above
/// the bar).
pub(crate) fn paint_meter(ui: &egui::Ui, rect: Rect, reading: Reading) {
    let gap = 2.0;
    let width = (rect.width() - gap) / 2.0;
    let left = Rect::from_min_size(rect.min, vec2(width, rect.height()));
    let right = Rect::from_min_size(
        pos2(left.right() + gap, rect.top()),
        vec2(width, rect.height()),
    );
    let level = reading.level;
    for (side, bar, mark) in [
        (left, level.left, level.mark_left),
        (right, level.right, level.mark_right),
    ] {
        let bar = meter_fraction(bar);
        paint_segment(ui, side, bar);
        let mark = meter_fraction(mark);
        if mark > bar + 0.005 {
            let y = side.bottom() - side.height() * mark;
            ui.painter().line_segment(
                [pos2(side.left(), y), pos2(side.right(), y)],
                Stroke::new(1.5, mark_color(mark)),
            );
        }
    }
}

/// A peak mark's color: the bar's color at that height (see [`paint_segment`]).
fn mark_color(fill: f32) -> Color32 {
    if fill > 0.9 {
        Color32::from_rgb(0xF2, 0x55, 0x4D)
    } else if fill > 0.72 {
        Color32::from_rgb(0xFD, 0xD8, 0x35)
    } else {
        Color32::from_rgb(0x43, 0xA0, 0x47)
    }
}

/// The gain scale left of the fader: where each mark's gain sits on the fader's travel
/// (for the fader whose 0 dB is volume `unity`), then −∞ at the bottom.
fn paint_gain_scale(ui: &egui::Ui, rect: Rect, area: Rect, unity: u8) {
    let visuals = ui.visuals();
    let weak = visuals.weak_text_color();
    let font = FontId::monospace(8.0);
    let top = db_value(127, unity);
    let mut placed: Vec<(f32, f32)> = Vec::with_capacity(GAIN_MARKS.len());
    for db in GAIN_MARKS {
        if db > top + 0.05 {
            continue;
        }
        let y = area.bottom() - area.height() * gain_fraction(db, unity);
        placed.push((db, y));
    }
    // Bottom up, so the quiet end (where the marks crowd) is thinned, not the top; the −∞
    // label at the bottom counts as the first one.
    let mut last_label = area.bottom() - 4.0;
    for &(db, y) in placed.iter().rev() {
        ui.painter().line_segment(
            [pos2(rect.right() - 4.0, y), pos2(rect.right(), y)],
            Stroke::new(1.0, weak.gamma_multiply(0.6)),
        );
        if last_label - y < LABEL_GAP {
            continue;
        }
        last_label = y;
        let text = if db > 0.05 {
            format!("+{db:.0}")
        } else {
            format!("{db:.0}")
        };
        ui.painter().text(
            pos2(rect.right() - 6.0, y),
            Align2::RIGHT_CENTER,
            text,
            font.clone(),
            weak,
        );
    }
    ui.painter().text(
        pos2(rect.right() - 6.0, area.bottom()),
        Align2::RIGHT_BOTTOM,
        "−∞",
        font,
        weak,
    );
}

/// The meter scale right of the meter (0 to -60 dBFS).
fn paint_meter_scale(ui: &egui::Ui, rect: Rect, area: Rect) {
    let visuals = ui.visuals();
    let weak = visuals.weak_text_color();
    let font = FontId::monospace(8.0);
    for db in METER_MARKS {
        let y = area.bottom() - area.height() * meter_db_fraction(db);
        ui.painter().line_segment(
            [pos2(rect.left(), y), pos2(rect.left() + 3.0, y)],
            Stroke::new(1.0, weak.gamma_multiply(0.6)),
        );
        ui.painter().text(
            pos2(rect.left() + 5.0, y),
            Align2::LEFT_CENTER,
            format!("{db:.0}"),
            font.clone(),
            weak,
        );
    }
    ui.painter().text(
        pos2(rect.right(), area.top()),
        Align2::RIGHT_TOP,
        "dB",
        FontId::monospace(7.0),
        weak,
    );
}

fn mute_solo(
    ui: &mut egui::Ui,
    rect: Rect,
    index: usize,
    row: &TrackRow,
    actions: &mut Vec<GridAction>,
) {
    let width = (rect.width() - 4.0) / 2.0;
    let mute_rect = Rect::from_min_size(rect.min, vec2(width, rect.height()));
    let solo_rect = Rect::from_min_size(
        pos2(rect.left() + width + 4.0, rect.top()),
        vec2(width, rect.height()),
    );
    let mute = ui.put(mute_rect, style::mute_button(row.muted));
    ui.ctx().accesskit_node_builder(mute.id, |node| {
        node.set_label(format!("Mute {}", row.name));
    });
    if mute.on_hover_text("Mute this track").clicked() {
        actions.push(GridAction::Command {
            command: Command::SetTrackMute {
                track: TrackIndex::new(index),
                mute: !row.muted,
            },
            merge: false,
        });
    }
    let solo = ui.put(solo_rect, style::solo_button(row.soloed));
    ui.ctx().accesskit_node_builder(solo.id, |node| {
        node.set_label(format!("Solo {}", row.name));
    });
    if solo.on_hover_text("Solo this track").clicked() {
        actions.push(GridAction::Command {
            command: Command::SetTrackSolo {
                track: TrackIndex::new(index),
                solo: !row.soloed,
            },
            merge: false,
        });
    }
}

fn mute_solo_score(
    ui: &mut egui::Ui,
    rect: Rect,
    media: Option<&MediaState>,
    actions: &mut Vec<GridAction>,
) {
    let width = (rect.width() - 4.0) / 2.0;
    let mute_rect = Rect::from_min_size(rect.min, vec2(width, rect.height()));
    let solo_rect = Rect::from_min_size(
        pos2(rect.left() + width + 4.0, rect.top()),
        vec2(width, rect.height()),
    );
    let state = media.cloned().unwrap_or_default();
    let mute = ui.put(mute_rect, style::mute_button(state.song_muted));
    ui.ctx().accesskit_node_builder(mute.id, |node| {
        node.set_label("Mute score");
    });
    if mute
        .on_hover_text("Silence the score's notes (its tracks keep their own mute and solo)")
        .clicked()
    {
        actions.push(GridAction::SetMedia {
            state: state.song_mute_toggled().to_json(),
            merge: false,
        });
    }
    let solo = ui.put(solo_rect, style::solo_button(state.song_soloed));
    ui.ctx().accesskit_node_builder(solo.id, |node| {
        node.set_label("Solo score");
    });
    if solo
        .on_hover_text("Hear only the score (the Audio and Video rows go silent)")
        .clicked()
    {
        actions.push(GridAction::SetMedia {
            state: state.song_solo_toggled().to_json(),
            merge: false,
        });
    }
}

/// The small symbol before a strip's second line.
#[derive(Debug, Clone, Copy)]
enum Symbol {
    /// A track's instrument.
    Instrument(gscore_model::InstrumentSymbol),
    /// The metronome strip.
    Metronome,
    /// The master strip, the sum of every track: a short waveform.
    Waveform,
    /// A media strip's own icon.
    Icon(icons::Icon),
}

/// A short waveform filling `rect`: a few cycles that swell and fade.
fn paint_waveform(painter: &egui::Painter, rect: Rect, ink: Color32) {
    const STEPS: usize = 40;
    let points = (0..=STEPS)
        .map(|step| {
            let t = step as f32 / STEPS as f32;
            let envelope = (std::f32::consts::PI * t).sin();
            let wave = (std::f32::consts::TAU * 2.5 * t).sin();
            pos2(
                rect.left() + rect.width() * t,
                rect.center().y - rect.height() * 0.48 * envelope * wave,
            )
        })
        .collect();
    painter.add(egui::Shape::line(points, Stroke::new(1.0, ink)));
}

#[allow(clippy::too_many_arguments)]
fn labels(
    ui: &mut egui::Ui,
    bottom: Rect,
    (name, performer): (&str, &str),
    preset: &str,
    symbol: Symbol,
    color: Color32,
    audible: bool,
    trailing: f32,
) {
    let visuals = ui.visuals().clone();
    let name_rect = Rect::from_min_size(
        pos2(bottom.left(), bottom.top() + 42.0),
        vec2(bottom.width() - trailing, 14.0),
    );
    // A silent track's name and color recede, so the strips show at a glance what plays.
    let name_ink = if audible {
        visuals.strong_text_color()
    } else {
        visuals.weak_text_color()
    };
    crate::app::track_label::paint(
        ui,
        name_rect,
        name,
        performer,
        FontId::proportional(10.0),
        name_ink,
    );
    let name_response = ui.interact(name_rect, ui.scope_id().with("mixer_name"), Sense::hover());
    name_response.on_hover_text(crate::app::track_label::full(name, performer));

    let preset_rect = Rect::from_min_size(
        pos2(bottom.left(), bottom.top() + 58.0),
        vec2(bottom.width() - trailing, 12.0),
    );
    let icon = Rect::from_min_size(
        pos2(preset_rect.left(), preset_rect.center().y - 5.0),
        vec2(10.0, 10.0),
    );
    let ink = visuals.weak_text_color();
    match symbol {
        Symbol::Instrument(instrument) => instrument::paint(ui.painter(), icon, instrument, ink),
        Symbol::Metronome => icons::paint(ui.painter(), icon, ink, icons::Icon::Metronome),
        Symbol::Waveform => paint_waveform(ui.painter(), icon, ink),
        Symbol::Icon(glyph) => icons::paint(ui.painter(), icon, ink, glyph),
    }
    let text_rect =
        Rect::from_min_max(pos2(icon.right() + 3.0, preset_rect.top()), preset_rect.max);
    ui.painter().with_clip_rect(text_rect).text(
        pos2(text_rect.left(), text_rect.center().y),
        Align2::LEFT_CENTER,
        preset,
        FontId::proportional(8.5),
        visuals.weak_text_color(),
    );
    let preset_response = ui.interact(
        preset_rect,
        ui.scope_id().with("mixer_preset"),
        Sense::hover(),
    );
    preset_response.on_hover_text(preset);

    let color_rect = Rect::from_min_size(
        pos2(bottom.left(), bottom.bottom() - 5.0),
        vec2(bottom.width(), 5.0),
    );
    ui.painter()
        .rect_filled(color_rect, 1.0, mixer::sounding_color(color, audible));
}

/// The fader travel for a volume, 0 (silence) to 1 (volume 127): `(v / 127)^(2/3)`. As the
/// gain is `40·log10(v / 127)` dB, the travel is `10^(dB / 60)` below the top: −6 dB sits
/// at 79%, −12 dB at 63%, −24 dB at 40% and −60 dB at 10%, so the loud end gets the most
/// room, as on a mixing desk.
fn fader_fraction(volume: u8) -> f32 {
    (f32::from(volume) / 127.0).powf(2.0 / 3.0).clamp(0.0, 1.0)
}

/// The volume at a fader position (the inverse of [`fader_fraction`]).
fn volume_at_fraction(fraction: f32) -> u8 {
    let volume = 127.0 * fraction.clamp(0.0, 1.0).powf(1.5);
    volume.round().clamp(0.0, 127.0) as u8
}

/// Where a gain `db` sits on the travel of the fader whose 0 dB is volume `unity`.
fn gain_fraction(db: f32, unity: u8) -> f32 {
    if !db.is_finite() {
        return 0.0;
    }
    // The exact (unrounded) volume, so the marks sit where the gain really is.
    let volume = f32::from(unity) * 10.0_f32.powf(db / 40.0);
    (volume / 127.0).powf(2.0 / 3.0).clamp(0.0, 1.0)
}

/// Where a meter level `db` sits on the dBFS scale (linear in decibels).
fn meter_db_fraction(db: f32) -> f32 {
    ((db - FLOOR_DB) / -FLOOR_DB).clamp(0.0, 1.0)
}

/// The meter fill for a linear 0..1 estimate, in dBFS.
fn meter_fraction(level: f32) -> f32 {
    if level <= 0.0 {
        return 0.0;
    }
    meter_db_fraction(20.0 * level.log10())
}

#[cfg(test)]
mod tests {
    use egui::{Rect, pos2, vec2};
    use gscore_model::MASTER_UNITY;

    use super::{
        InputView, LatencyView, MixerState, Reading, STRIP_WIDTH, TRACK_UNITY, buttons_and_stomp,
        fader_fraction, gain_fraction, input_strip, trim_db, trim_value, volume_at_fraction,
    };

    #[test]
    fn monitor_fader_preserves_unity_and_has_room_for_boost() {
        assert_eq!(super::monitor_gain(super::MONITOR_UNITY), 1.0);
        assert_eq!(super::monitor_gain(127), 4.0);
        for value in 0..=127 {
            assert_eq!(super::monitor_value(super::monitor_gain(value)), value);
        }
    }

    #[test]
    fn an_estimate_is_split_by_the_pan_and_a_measurement_kept_as_it_is() {
        let middle = Reading::estimated(0.5, 64);
        assert!((middle.level.left - middle.level.right).abs() < 0.01);
        assert!(!middle.measured);
        let left = Reading::estimated(0.5, 0);
        assert_eq!(left.level.right, 0.0);
        assert_eq!(
            left.level.mark_left, left.level.left,
            "an estimate has no hold"
        );
        assert_eq!(left.bar(), 0.5);
        let level = gscore_audio::Level {
            left: 0.2,
            right: 0.4,
            mark_left: 0.6,
            mark_right: 0.4,
        };
        let measured = Reading::measured(level);
        assert!(measured.measured);
        assert_eq!(measured.level, level);
        assert_eq!(measured.bar(), 0.4);
    }

    #[test]
    fn a_track_with_a_plugin_reserves_an_editor_icon_beside_the_stomp_box() {
        let row = Rect::from_min_size(pos2(0.0, 0.0), vec2(140.0, 20.0));
        let (buttons, stomp, none) = buttons_and_stomp(row, false);
        assert!(none.is_none());
        let (buttons_with, stomp_with, editor) = buttons_and_stomp(row, true);
        let editor = editor.expect("a plugin gets its icon");
        assert_eq!(stomp, stomp_with, "the stomp box stays where it was");
        assert!(editor.right() <= stomp.left());
        assert!(buttons_with.right() <= editor.left());
        assert!(buttons_with.width() < buttons.width());
    }

    #[test]
    fn the_trim_knob_covers_24_db_either_way_with_0_db_in_the_middle() {
        assert_eq!(trim_value(0.0), 64);
        assert_eq!(trim_db(64), 0.0);
        assert_eq!(trim_value(-24.0), 0);
        assert_eq!(trim_value(30.0), 127);
        assert!((trim_db(trim_value(6.0)) - 6.0).abs() < 0.2);
    }

    #[test]
    fn mixer_input_strip() {
        let _gpu = crate::test_support::lock_gpu();
        let input = InputView {
            configured: true,
            muted: false,
            peak: 0.35,
            trim_db: 4.5,
            level: 0.8,
            latency: Some(LatencyView {
                total_ms: 14.2,
                input_ms: 3.1,
                plugins_ms: 0.0,
            }),
            waiting: false,
        };
        let mut harness = egui_kittest::Harness::builder()
            .with_size(vec2(STRIP_WIDTH, 420.0))
            .wgpu()
            .build_ui(move |ui| {
                let mut state = MixerState::default();
                let mut actions = Vec::new();
                input_strip(
                    ui,
                    input,
                    Some("Clean Guitar"),
                    420.0,
                    &mut state,
                    &mut actions,
                );
            });
        harness.run();
        harness.snapshot("mixer_input_strip");
    }

    #[test]
    fn the_fader_travel_is_logarithmic_with_room_at_the_loud_end() {
        assert!((fader_fraction(127) - 1.0).abs() < 1e-6);
        assert!(fader_fraction(0).abs() < 1e-6);
        assert!((gain_fraction(0.0, TRACK_UNITY) - 1.0).abs() < 1e-4);
        assert!((gain_fraction(-12.0, TRACK_UNITY) - 0.631).abs() < 0.01);
        assert!((gain_fraction(-60.0, TRACK_UNITY) - 0.1).abs() < 0.01);
        // The master's 0 dB (its default) sits below the top: it has headroom.
        let unity = gain_fraction(0.0, MASTER_UNITY);
        assert!((unity - fader_fraction(MASTER_UNITY)).abs() < 1e-4);
        assert!(unity < 0.9, "{unity}");
        for volume in 0..=127_u8 {
            assert_eq!(volume_at_fraction(fader_fraction(volume)), volume);
        }
    }
}
