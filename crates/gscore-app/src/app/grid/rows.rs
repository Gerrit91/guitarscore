//! The track column of the song grid: one row per track with its color, name and mixer.

use egui::{Align2, Color32, FontId, Rect, Sense, Vec2, pos2, vec2};
use gscore_edit::{ActionId, Command, Keymap};
use gscore_model::{MasterMix, MixTarget, TrackColor, TrackIndex, TrackSound};

use crate::app::media::{ColorRow, Level, MediaState};
use crate::app::{icons, instrument, style, swatches};
use crate::document::Document;

use super::lane::{LaneKind, LaneOwner, Lanes};
use super::{GridAction, GridView, ROW_HEIGHT, RULER_HEIGHT, bar, mixer};

/// The control id of the Audio row's decibel field, away from the tracks' (0..n), the
/// master's (`usize::MAX`) and the buses' and metronome's.
pub(super) const MEDIA_AUDIO_ID: usize = usize::MAX - 5;
/// The control id of the Video row's decibel field.
pub(super) const MEDIA_VIDEO_ID: usize = usize::MAX - 6;

/// What a track row shows; a snapshot taken before drawing so the song is not borrowed
/// while the widgets run.
pub(super) struct TrackRow {
    pub(super) name: String,
    pub(super) performer: String,
    pub(super) color: TrackColor,
    pub(super) muted: bool,
    pub(super) soloed: bool,
    /// Whether the track is heard: not muted, and soloed if anything is soloed. Silent tracks
    /// are drawn dimmed everywhere, so it is obvious what plays.
    pub(super) audible: bool,
    /// The instrument family, shown as an icon.
    pub(super) instrument: gscore_model::InstrumentSymbol,
    /// The instrument preset's name, for the mixer strip.
    pub(super) preset: String,
    /// The track's volume and pan, for the mixer strips.
    pub(super) volume: u8,
    pub(super) pan: u8,
    /// The reverb and chorus sends, for the mixer strips.
    pub(super) reverb: u8,
    pub(super) chorus: u8,
    /// Whether it is a drum kit (its parts can open as strips).
    pub(super) drums: bool,
    /// Whether the score's current view shows the track (its eye).
    pub(super) shown: bool,
    /// A stringed track (a tuning, not drums): the input can be monitored through its
    /// chain (the loudspeaker).
    pub(super) stringed: bool,
    /// Its volume, and its pan, change within the song.
    pub(super) changes: [bool; 2],
    /// The instrument's full name, for the row's tooltip.
    description: String,
    sound: Option<TrackSound>,
}

impl TrackRow {
    /// Shows the volume and pan the track's changes have reached instead of the mixer's own.
    pub(super) fn follow(&mut self, mix: gscore_play::AutomatedMix) {
        self.volume = mix.volume.unwrap_or(self.volume);
        self.pan = mix.pan.unwrap_or(self.pan);
        if let Some(sound) = &mut self.sound {
            sound.volume = self.volume;
            sound.pan = self.pan;
        }
    }
}

/// The size of a row's eye.
const EYE_SIZE: f32 = 14.0;
/// The box the rows' icons are drawn in: one less than the pixels they take, as in the
/// toolbar's buttons.
const ICON_SIZE: f32 = 15.0;

/// A snapshot of the track rows; `shown` are the tracks the score's view shows.
pub(super) fn track_rows(
    document: &Document,
    shown: &[usize],
    sound: &crate::app::tab::SongSound,
) -> Vec<TrackRow> {
    // A soloed track silences every track that is not soloed.
    let any_soloed = document.song().tracks().any(|track| track.is_soloed());
    document
        .song()
        .tracks()
        .map(|track| TrackRow {
            name: track.name().to_owned(),
            performer: sound.performer(track.index().get()).to_owned(),
            color: track.color(),
            muted: track.is_muted(),
            soloed: track.is_soloed(),
            audible: !track.is_muted() && (!any_soloed || track.is_soloed()),
            instrument: instrument::derived(&track, document.song().track_sound(track.index())),
            preset: document.song().track_sound(track.index()).map_or_else(
                || "No sound".to_owned(),
                |sound| {
                    if sound.percussion {
                        "Drum kit".to_owned()
                    } else {
                        gscore_model::program_name(sound.program).to_owned()
                    }
                },
            ),
            volume: document
                .song()
                .track_sound(track.index())
                .map_or(104, |sound| sound.volume),
            pan: document
                .song()
                .track_sound(track.index())
                .map_or(64, |sound| sound.pan),
            reverb: document
                .song()
                .track_sound(track.index())
                .map_or(0, |sound| sound.reverb),
            chorus: document
                .song()
                .track_sound(track.index())
                .map_or(0, |sound| sound.chorus),
            drums: document
                .song()
                .track_sound(track.index())
                .is_some_and(|sound| sound.percussion),
            shown: shown.contains(&track.index().get()),
            stringed: track.tuning().ok().flatten().is_some()
                && !document
                    .song()
                    .track_sound(track.index())
                    .is_some_and(|sound| sound.percussion),
            changes: [MixTarget::Volume, MixTarget::Pan].map(|target| {
                (0..document.song().measure_count()).any(|bar| {
                    let bar = gscore_model::MeasureIndex::new(bar);
                    let points = document.song().mix_points(track.index(), bar);
                    points.iter().any(|point| point.target == target)
                })
            }),
            description: track
                .instrument_name()
                .map_or_else(|| track.name().to_owned(), str::to_owned),
            sound: document.song().track_sound(track.index()),
        })
        .collect()
}

/// The track column's top line: the track actions and the mixer switch. It stays at the
/// top while the track rows below scroll. Returns where a jump to a section scrolls the grid to.
pub(super) fn header(
    ui: &mut egui::Ui,
    rows: &[TrackRow],
    view: GridView,
    near: super::NearSections,
    keymap: &Keymap,
    actions: &mut Vec<GridAction>,
) -> Option<f32> {
    let header = ui.allocate_ui_with_layout(
        vec2(view.track_column, RULER_HEIGHT),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.spacing_mut().interact_size.y = 16.0;
            bar::header(ui, rows, view, Some(near), keymap, actions)
        },
    );
    header.inner
}

/// The track column under it: color, instrument, name and mixer for every track, the
/// media's rows, then the master row.
#[allow(clippy::too_many_arguments)]
pub(super) fn body(
    ui: &mut egui::Ui,
    rows: &[TrackRow],
    lanes: &Lanes,
    media: Option<&MediaState>,
    master: MasterMix,
    view: GridView,
    keymap: &Keymap,
    levels: &[f32],
    mixer_state: &mut super::strips::MixerState,
    actions: &mut Vec<GridAction>,
) {
    let height = view.height();
    ui.allocate_ui_with_layout(
        vec2(view.track_column, height),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            // Sliders and buttons fit inside a row: at the app's usual 24-pixel control
            // height a slider would reach below its row and push the next row down, out of
            // line with the matrix.
            ui.spacing_mut().interact_size.y = 16.0;
            for (index, row) in rows.iter().enumerate() {
                let level = levels.get(index).copied().unwrap_or(0.0);
                track_header(
                    ui,
                    index,
                    rows.len(),
                    row,
                    view,
                    keymap,
                    level,
                    mixer_state,
                    actions,
                );
                let mut own = lanes.open.iter();
                for lane in own.by_ref().filter(|lane| lane.open.track() == Some(index)) {
                    super::lane::header(ui, lane, Some(row), view, actions);
                }
            }
            // The media's own rows, before the master: the recording and the video, each
            // with its mute, solo and level.
            let heard = view.media_heard;
            let mut index = rows.len();
            if let Some(media) = media {
                if media.source.is_some() {
                    media_header(
                        ui,
                        index,
                        view,
                        MediaKind::Audio,
                        media,
                        media.recording,
                        heard.recording,
                        mixer_state,
                        actions,
                    );
                    index = index.saturating_add(1);
                }
                if media.has_video() {
                    media_header(
                        ui,
                        index,
                        view,
                        MediaKind::Video,
                        media,
                        media.video_level,
                        heard.video,
                        mixer_state,
                        actions,
                    );
                }
            }
            // The track levels already include the master (the sequence plays the mixed
            // volumes), so the loudest track is the master's level.
            let master_level = levels.iter().copied().fold(0.0_f32, f32::max);
            bar::master_row(
                ui,
                view,
                lanes.master_changes(),
                master,
                master_level,
                media,
                mixer_state,
                actions,
            );
            let own = lanes.open.iter();
            for lane in own.filter(|lane| lane.open.track().is_none()) {
                super::lane::header(ui, lane, None, view, actions);
            }
        },
    );
}

/// The two media rows' kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MediaKind {
    Audio,
    Video,
}

impl MediaKind {
    pub(super) fn label(self) -> &'static str {
        match self {
            MediaKind::Audio => "Audio",
            MediaKind::Video => "Video",
        }
    }

    pub(super) fn id(self) -> usize {
        match self {
            MediaKind::Audio => MEDIA_AUDIO_ID,
            MediaKind::Video => MEDIA_VIDEO_ID,
        }
    }

    pub(super) fn color_row(self) -> ColorRow {
        match self {
            MediaKind::Audio => ColorRow::Audio,
            MediaKind::Video => ColorRow::Video,
        }
    }

    pub(super) fn icon(self) -> icons::Icon {
        match self {
            MediaKind::Audio => icons::Icon::Disc,
            MediaKind::Video => icons::Icon::Camera,
        }
    }
}

/// The place of the color strip at the left of the row `rect`.
pub(super) fn swatch_rect(rect: Rect) -> Rect {
    Rect::from_min_size(
        pos2(rect.left() + 3.0, rect.top() + 4.0),
        vec2(5.0, ROW_HEIGHT - 8.0),
    )
}

/// The color strip of a row that is no track; a click opens the colors.
pub(super) fn color_swatch(
    ui: &egui::Ui,
    rect: Rect,
    row: ColorRow,
    media: Option<&MediaState>,
    view: GridView,
    audible: bool,
    actions: &mut Vec<GridAction>,
) {
    let (name, usual) = match row {
        ColorRow::Audio => ("Audio color", ui.visuals().selection.bg_fill),
        ColorRow::Video => ("Video color", ui.visuals().selection.bg_fill),
        ColorRow::Master => ("Master color", ui.visuals().weak_text_color()),
    };
    let swatch = swatch_rect(rect);
    let own = view.colors.get(row);
    let shown = own.map_or(usual, color32);
    let painter = ui.painter();
    painter.rect_filled(swatch, 1.0, mixer::sounding_color(shown, audible));
    // A little wider than it looks, to be hit.
    let place = Rect::from_x_y_ranges(rect.left()..=swatch.right() + 3.0, rect.y_range());
    let response = ui.interact(place, ui.scope_id().with(name), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let mut push = |color: Option<TrackColor>, merge: bool| {
        let mut next = media.cloned().unwrap_or_default();
        next.colors.set(row, color);
        let state = next.to_json();
        actions.push(GridAction::SetMedia { state, merge });
    };
    egui::Popup::menu(&response)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(swatches::CHOOSER_WIDTH);
            let mut color =
                own.unwrap_or_else(|| TrackColor::from_parts(usual.r(), usual.g(), usual.b()));
            if let Some(chosen) = swatches::chooser(ui, &mut color) {
                push(Some(color), swatches::goes_on(ui, chosen));
                if chosen == swatches::Chosen::Preset {
                    ui.close();
                }
            }
            ui.add_space(6.0);
            if ui
                .add_enabled(own.is_some(), egui::Button::new("No color"))
                .clicked()
            {
                push(None, false);
                ui.close();
            }
        });
    response
        .on_hover_text(format!("{name} — click to change"))
        .on_hover_cursor(egui::CursorIcon::PointingHand);
}

/// The level of `kind` in `state`.
fn level_mut(state: &mut MediaState, kind: MediaKind) -> &mut Level {
    match kind {
        MediaKind::Audio => &mut state.recording,
        MediaKind::Video => &mut state.video_level,
    }
}

/// A row's stomp box, which opens a sound chain: blue while its window is open, pale while
/// the row is not heard. True when clicked.
fn stomp_box(
    ui: &egui::Ui,
    rect: Rect,
    id: (&'static str, usize),
    open: bool,
    audible: bool,
    label: &str,
    tip: &str,
) -> bool {
    let response = ui.interact(rect, ui.scope_id().with(id), Sense::click());
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(label);
        node.set_role(egui::Role::Button);
        node.set_toggled(open.into());
    });
    let visuals = ui.visuals();
    let painter = ui.painter();
    if open {
        painter.rect_filled(rect, 4.0, style::tokens(ui).accent);
    } else if response.hovered() || response.has_focus() {
        painter.rect_filled(rect, 4.0, visuals.widgets.hovered.weak_bg_fill);
    }
    let ink = if open {
        style::tokens(ui).on_accent
    } else if audible {
        visuals.text_color()
    } else {
        visuals.weak_text_color()
    };
    icons::paint(painter, rect.shrink(1.5), ink, icons::Icon::StompBox);
    response.on_hover_text(tip).clicked()
}

/// A media row: the source's icon and name, its mute, solo, volume and level. A click
/// never moves the cursor or shows a track: these rows are not song tracks.
#[allow(clippy::too_many_arguments)]
fn media_header(
    ui: &mut egui::Ui,
    index: usize,
    view: GridView,
    kind: MediaKind,
    media: &MediaState,
    level: Level,
    audible: bool,
    mixer_state: &mut super::strips::MixerState,
    actions: &mut Vec<GridAction>,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.max_rect().width(), ROW_HEIGHT), Sense::hover());
    let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(rect));
    let painter = ui.painter().clone();
    let visuals = ui.visuals().clone();
    ui.spacing_mut().interact_size.y = 16.0;
    if index % 2 == 1 {
        painter.rect_filled(rect, 0.0, visuals.faint_bg_color);
    }
    let swatch = swatch_rect(rect);
    let icon = Rect::from_center_size(
        pos2(swatch.right() + 13.0, rect.center().y),
        vec2(14.0, 14.0),
    );
    icons::paint(
        &painter,
        icon.expand(0.5),
        if audible {
            visuals.text_color()
        } else {
            visuals.weak_text_color()
        },
        kind.icon(),
    );
    let controls = mixer::controls_rect(rect);
    let name_rect = Rect::from_min_max(
        pos2(swatch.right() + 28.0, rect.top()),
        pos2(controls.left(), rect.bottom()),
    );
    // The video row names only the kind; its title has room in the matrix row.
    painter.with_clip_rect(name_rect).text(
        pos2(name_rect.left(), rect.center().y),
        Align2::LEFT_CENTER,
        kind.label(),
        FontId::proportional(12.0),
        if audible {
            visuals.text_color()
        } else {
            visuals.weak_text_color()
        },
    );
    // A click anywhere on the row only hovers: media rows are not the song's tracks. A
    // double click on the Video row opens its link dialogue.
    let video = (kind == MediaKind::Video)
        .then(|| media.active_video())
        .flatten();
    let name = kind.label();
    let row = ui.interact(
        rect,
        ui.scope_id().with(("media_row", kind.label())),
        Sense::click(),
    );
    ui.ctx().accesskit_node_builder(row.id, |node| {
        node.set_label(format!("{} row: {name}", kind.label()));
        node.set_role(egui::Role::Group);
    });
    super::lane::media_menu(&row, view, actions);
    color_swatch(
        ui,
        rect,
        kind.color_row(),
        Some(media),
        view,
        audible,
        actions,
    );
    if kind == MediaKind::Video && row.double_clicked() {
        actions.push(GridAction::EditVideoLink);
    }
    row.on_hover_text(match kind {
        MediaKind::Audio => "The recording (not a song track)".to_owned(),
        MediaKind::Video => video.map_or_else(
            || "No video is linked".to_owned(),
            |video| {
                let id = &video.video;
                if video.title.trim().is_empty() {
                    format!("YouTube video {id} (double-click: link a video…)")
                } else {
                    format!(
                        "{} — youtu.be/{id} (double-click: link a video…)",
                        video.title.trim()
                    )
                }
            },
        ),
    });
    if kind == MediaKind::Audio
        && stomp_box(
            ui,
            mixer::stomp_rect(rect),
            ("media_stomp", 0),
            view.chains.recording,
            audible,
            super::strips::RECORDING_CHAIN,
            super::strips::RECORDING_CHAIN_TIP,
        )
    {
        actions.push(GridAction::ToggleRecordingChain);
    }
    // Mute and solo, in the same columns as the tracks' own buttons. While the audio is
    // switched off (the strip's power), the rows show their state but cannot change it.
    let can = media.enabled;
    let mute = ui
        .add_enabled_ui(can, |ui| {
            ui.put(mixer::mute_rect(rect), style::mute_button(level.muted))
        })
        .inner
        .on_hover_text(format!("Mute the {}", kind.label().to_lowercase()));
    ui.ctx().accesskit_node_builder(mute.id, |node| {
        node.set_label(format!("Mute {}", kind.label()));
    });
    if can && mute.clicked() {
        let mut next = media.clone();
        level_mut(&mut next, kind).toggle_mute();
        actions.push(GridAction::SetMedia {
            state: next.to_json(),
            merge: false,
        });
    }
    let solo = ui
        .add_enabled_ui(can, |ui| {
            ui.put(mixer::solo_rect(rect), style::solo_button(level.soloed))
        })
        .inner
        .on_hover_text(format!(
            "Solo the {}: only it is heard (the score is silent)",
            kind.label().to_lowercase()
        ));
    ui.ctx().accesskit_node_builder(solo.id, |node| {
        node.set_label(format!("Solo {}", kind.label()));
    });
    if can && solo.clicked() {
        let mut next = media.clone();
        level_mut(&mut next, kind).toggle_solo();
        actions.push(GridAction::SetMedia {
            state: next.to_json(),
            merge: false,
        });
    }
    // Volume, and the decibel field beside it.
    let mut volume = level_to_value(level.volume);
    let slider = ui
        .add_enabled_ui(can, |ui| {
            ui.put(
                mixer::volume_rect(rect),
                mixer::volume_slider(&mut volume, 0..=127),
            )
        })
        .inner;
    ui.ctx().accesskit_node_builder(slider.id, |node| {
        node.set_label(format!("{} volume", kind.label()));
    });
    slider.clone().on_hover_text(format!(
        "{} volume {}",
        kind.label(),
        mixer::db_text(volume, mixer::TRACK_UNITY)
    ));
    if slider.drag_started() || slider.drag_stopped() {
        actions.push(GridAction::BreakMerge);
    }
    if can && slider.changed() && volume != level_to_value(level.volume) {
        let mut next = media.clone();
        level_mut(&mut next, kind).volume = f32::from(volume) / 127.0;
        actions.push(GridAction::SetMedia {
            state: next.to_json(),
            merge: slider.dragged() && !slider.drag_started() && !slider.clicked(),
        });
    }
    ui.add_enabled_ui(can, |ui| {
        mixer::db_field(
            ui,
            mixer::db_rect(rect),
            &mut mixer_state.editing_db,
            kind.id(),
            volume,
            mixer::TRACK_UNITY,
            slider.dragged(),
            &format!("{} volume", kind.label()),
            |volume| {
                let mut next = media.clone();
                level_mut(&mut next, kind).volume = f32::from(volume) / 127.0;
                actions.push(GridAction::SetMedia {
                    state: next.to_json(),
                    merge: false,
                });
            },
        );
    });
    mixer::paint_activity(
        ui,
        mixer::activity_rect(rect),
        if audible && can {
            f32::from(level_to_value(level.volume)) / 127.0
        } else {
            0.0
        },
    );
}

/// A media level's volume as a fader value (0 to 127).
pub(super) fn level_to_value(volume: f32) -> u8 {
    (volume.clamp(0.0, 1.0) * 127.0).round().clamp(0.0, 127.0) as u8
}

/// A stringed track's loudspeaker: lit (accent) while the input is monitored through its
/// chain; a click moves monitoring here, or stops it on the lit one.
pub(super) fn monitor_speaker(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    rect: Rect,
    index: usize,
    row: &TrackRow,
    view: GridView,
    actions: &mut Vec<GridAction>,
) {
    let on = view.monitored == Some(index);
    let response = ui.interact(
        rect,
        ui.scope_id().with(("track_monitor", index)),
        Sense::click(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::CheckBox,
            true,
            on,
            format!("Hear your input through {}", row.name),
        )
    });
    let visuals = ui.visuals();
    if response.hovered() {
        painter.rect_filled(rect, 3.0, visuals.widgets.hovered.weak_bg_fill);
    }
    let ink = if on {
        style::tokens(ui).accent
    } else {
        visuals.weak_text_color().gamma_multiply(0.6)
    };
    icons::paint(
        painter,
        Rect::from_center_size(rect.center(), Vec2::splat(ICON_SIZE)),
        ink,
        icons::Icon::Speaker,
    );
    if response
        .on_hover_text(if on {
            "You hear your input through this track\u{2019}s sound chain: click to stop"
        } else {
            "Hear your input (guitar, bass) through this track\u{2019}s sound chain"
        })
        .clicked()
    {
        actions.push(GridAction::ToggleMonitor { track: index });
    }
}

/// One track row: click to show the track, right-click for track commands.
#[allow(clippy::too_many_arguments)]
fn track_header(
    ui: &mut egui::Ui,
    index: usize,
    count: usize,
    row: &TrackRow,
    view: GridView,
    keymap: &Keymap,
    level: f32,
    mixer_state: &mut super::strips::MixerState,
    actions: &mut Vec<GridAction>,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(view.track_column, ROW_HEIGHT), Sense::hover());
    // The row's widgets go into a child limited to the row: placing them in the column
    // itself would move its layout cursor and shift the rows below out of line with the
    // matrix.
    let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(rect));
    let response = ui.interact(
        rect,
        ui.scope_id().with(("track_row", index)),
        Sense::click(),
    );
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(format!("Track {}: {}", index.saturating_add(1), row.name));
        node.set_role(egui::Role::Button);
    });
    let painter = ui.painter().clone();
    let visuals = ui.visuals().clone();
    if view.stripes && index % 2 == 1 {
        painter.rect_filled(rect, 0.0, visuals.faint_bg_color);
    }
    if index == view.shown_track {
        painter.rect_filled(rect, 3.0, visuals.selection.bg_fill.gamma_multiply(0.18));
    }
    // The track's color, then its instrument tag and name. A silent track recedes, and so
    // does every track while the score is silent (a media row soloed, or the Master row
    // muted): they look exactly like muted tracks.
    let audible = row.audible && view.song_heard;
    let ink = if audible {
        visuals.text_color()
    } else {
        visuals.weak_text_color()
    };
    let swatch = Rect::from_min_size(
        pos2(rect.left() + 3.0, rect.top() + 4.0),
        vec2(5.0, ROW_HEIGHT - 8.0),
    );
    painter.rect_filled(
        swatch,
        1.0,
        mixer::sounding_color(color32(row.color), audible),
    );
    let icon = Rect::from_center_size(
        pos2(swatch.right() + 13.0, rect.center().y),
        vec2(14.0, 14.0),
    );
    instrument::paint(&painter, icon, row.instrument, ink);
    // The sound chain's stomp box, left of mute and solo (the mixer strip has one too).
    // Blue while the chain's window is open, which also says whose it is.
    let stomp = mixer::stomp_rect(rect);
    if stomp_box(
        ui,
        stomp,
        ("track_stomp", index),
        view.chains.of_track(index),
        audible,
        &format!("Sound chain for {}", row.name),
        "Open this track's sound chain: its blocks, its strings and the tone",
    ) {
        actions.push(GridAction::ToggleSoundChain { track: index });
    }
    // The loudspeaker, left of the stomp box (desktop): hear the input through this
    // track's chain. Every row keeps its place, so the eyes stay in one column.
    let eye_right = if view.monitor_available {
        let speaker = Rect::from_center_size(
            pos2(stomp.left() - EYE_SIZE / 2.0 - 3.0, rect.center().y),
            vec2(EYE_SIZE + 4.0, ROW_HEIGHT - 4.0),
        );
        if row.stringed {
            monitor_speaker(ui, &painter, speaker, index, row, view, actions);
        }
        speaker.left()
    } else {
        stomp.left()
    };
    // The eye, left of the stomp box: whether the score's view shows the track.
    let eye = Rect::from_center_size(
        pos2(eye_right - EYE_SIZE / 2.0 - 3.0, rect.center().y),
        vec2(EYE_SIZE + 4.0, ROW_HEIGHT - 4.0),
    );
    let name_rect = Rect::from_min_max(
        pos2(swatch.right() + 28.0, rect.top()),
        pos2(eye.left() - 2.0, rect.bottom()),
    );
    crate::app::track_label::paint(
        ui,
        name_rect,
        &row.name,
        &row.performer,
        FontId::proportional(12.0),
        ink,
    );

    let eye_response = ui.interact(
        eye,
        ui.scope_id().with(("track_eye", index)),
        Sense::click(),
    );
    eye_response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::CheckBox,
            true,
            row.shown,
            format!("Show {} in the score view", row.name),
        )
    });
    if eye_response.hovered() {
        painter.rect_filled(eye, 3.0, visuals.widgets.hovered.weak_bg_fill);
    }
    let eye_ink = if row.shown {
        visuals.text_color()
    } else {
        visuals.weak_text_color().gamma_multiply(0.5)
    };
    icons::paint(
        &painter,
        Rect::from_center_size(eye.center(), Vec2::splat(ICON_SIZE)),
        eye_ink,
        icons::Icon::Eye,
    );
    if eye_response
        .on_hover_text(if row.shown {
            "Shown in the score view: click to leave it out"
        } else {
            "Not in the score view: click to show it"
        })
        .clicked()
    {
        actions.push(GridAction::ToggleShown { track: index });
    }

    // Mute and solo, on the right of the name: red and amber, filled while engaged. They
    // stay live while the score is silent: the row is dimmed like a muted track, but its
    // own mute and solo can still be set for when the score is heard again.
    let mute = mixer::mute_rect(rect);
    let solo = mixer::solo_rect(rect);
    let mute_response = ui.put(mute, style::mute_button(row.muted));
    if mute_response.on_hover_text("Mute this track").clicked() {
        actions.push(GridAction::Command {
            command: Command::SetTrackMute {
                track: TrackIndex::new(index),
                mute: !row.muted,
            },
            merge: false,
        });
    }
    let solo_response = ui.put(solo, style::solo_button(row.soloed));
    if solo_response.on_hover_text("Solo this track").clicked() {
        actions.push(GridAction::Command {
            command: Command::SetTrackSolo {
                track: TrackIndex::new(index),
                solo: !row.soloed,
            },
            merge: false,
        });
    }

    // Volume and pan.
    let volume_rect = mixer::volume_rect(rect);
    let (volume_value, pan_value) = row
        .sound
        .map_or((104, 64), |sound| (sound.volume, sound.pan));
    let mut volume = volume_value;
    let fader = mixer::volume_fader(
        ui,
        volume_rect,
        &mut volume,
        mixer_state,
        index,
        mixer::TRACK_UNITY,
    );
    let volume_response = fader.response.clone();
    let reset = fader.reset;
    ui.ctx()
        .accesskit_node_builder(volume_response.id, |node| node.set_label("Volume"));
    volume_response.clone().on_hover_text(format!(
        "Volume {volume} — {} (double-click: 0 dB)",
        mixer::db_text(volume, mixer::TRACK_UNITY)
    ));
    // A press starts a new undo step; the release needs no boundary of its own, so a double
    // click's reset can continue its first press as one step.
    if volume_response.drag_started() && !(fader.double || reset) {
        actions.push(GridAction::BreakMerge);
    }
    if (volume_response.changed() || reset) && volume != volume_value {
        let command = Command::SetTrackVolume {
            track: TrackIndex::new(index),
            volume,
        };
        if reset {
            // The whole double click is one undo step: the reset completes its first press.
            actions.push(GridAction::JoinPrevious(Box::new(GridAction::Command {
                command,
                merge: true,
            })));
        } else if volume_response.dragged()
            && !volume_response.drag_started()
            && !volume_response.clicked()
        {
            actions.push(GridAction::Command {
                command,
                merge: true,
            });
        } else {
            actions.push(GridAction::Command {
                command,
                merge: false,
            });
        }
    }
    // The gain in text is a field too: click it to type a level, as in the mixer.
    mixer::db_field(
        ui,
        mixer::db_rect(rect),
        &mut mixer_state.editing_db,
        index,
        volume,
        mixer::TRACK_UNITY,
        volume_response.dragged(),
        "Volume",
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
    let pan_rect = mixer::pan_rect(rect);
    let knob = mixer::pan_knob(ui, pan_rect, pan_value, index, "Pan");
    if knob.boundary {
        actions.push(GridAction::BreakMerge);
    }
    if let Some((pan, merge)) = knob.change {
        actions.push(GridAction::Command {
            command: Command::SetTrackPan {
                track: TrackIndex::new(index),
                pan,
            },
            merge,
        });
    }
    mixer::paint_activity(ui, mixer::activity_rect(rect), level);
    let meter = mixer::activity_rect(rect);
    let activity = ui.interact(
        meter,
        ui.scope_id().with(("activity", index)),
        Sense::hover(),
    );
    ui.ctx().accesskit_node_builder(activity.id, |node| {
        node.set_label(format!("Output activity {}", row.name));
    });
    activity.on_hover_text("Output activity (estimated from recent notes)");
    let mut tip = format!(
        "{} — {}\nDouble-click the name to rename",
        row.description,
        crate::app::track_label::full(&row.name, &row.performer)
    );
    if !view.song_heard
        && let Some(reason) = view.song_silence
    {
        tip.push('\n');
        tip.push_str(reason);
    }

    response.clone().on_hover_text(tip);
    if response.clicked() {
        let measure = view.cursor_measure;
        actions.push(GridAction::MoveCursor {
            track: index,
            measure,
        });
    }
    // A double click on the name opens the track's properties, as Guitar Pro's track headers
    // do; a single click still shows the track (and moves the cursor to its bar).
    if response.double_clicked()
        && response
            .interact_pointer_pos()
            .is_some_and(|pos| name_rect.contains(pos))
    {
        actions.push(GridAction::TrackProperties { track: index });
    }
    response.context_menu(|ui| {
        if ui.button("Track properties…").clicked() {
            actions.push(GridAction::TrackProperties { track: index });
            ui.close();
        }
        ui.separator();
        let key = crate::app::toolbar::menu_shortcut(keymap, ActionId::AddTrack);
        if ui
            .add(egui::Button::new("Add track below…").shortcut_text(key))
            .clicked()
        {
            actions.push(GridAction::NewTrack {
                at: index.saturating_add(1),
            });
            ui.close();
        }
        if ui
            .add_enabled(count > 1, egui::Button::new("Delete track"))
            .on_disabled_hover_text("A song has at least one track")
            .clicked()
        {
            actions.push(GridAction::Command {
                command: Command::DeleteTrack {
                    track: TrackIndex::new(index),
                },
                merge: false,
            });
            ui.close();
        }
        if ui.button("Duplicate track").clicked() {
            actions.push(GridAction::Command {
                command: Command::DuplicateTrack {
                    track: TrackIndex::new(index),
                },
                merge: false,
            });
            ui.close();
        }
        ui.separator();
        let owner = LaneOwner::Track(index);
        super::lane::row_menu(ui, owner, &LaneKind::TRACK, &row.changes, view, actions);
        ui.separator();
        if ui
            .add_enabled(index > 0, egui::Button::new("Move up"))
            .clicked()
        {
            actions.push(GridAction::Command {
                command: Command::MoveTrack {
                    from: TrackIndex::new(index),
                    to: TrackIndex::new(index.saturating_sub(1)),
                },
                merge: false,
            });
            ui.close();
        }
        if ui
            .add_enabled(
                index.saturating_add(1) < count,
                egui::Button::new("Move down"),
            )
            .clicked()
        {
            actions.push(GridAction::Command {
                command: Command::MoveTrack {
                    from: TrackIndex::new(index),
                    to: TrackIndex::new(index.saturating_add(1)),
                },
                merge: false,
            });
            ui.close();
        }
    });
}

/// A track color as an egui color.
pub(in crate::app) fn color32(color: TrackColor) -> Color32 {
    let (red, green, blue) = color.parts();
    Color32::from_rgb(red, green, blue)
}
