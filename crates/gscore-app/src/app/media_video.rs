//! A YouTube video linked to a song (M27): File › Sync Audio › Link YouTube Video… keeps
//! the video's id and one offset with the song. The song is synced to a recording; the video
//! is an optional layer over that sync. The video's time is the recording's time plus the
//! offset, and playback drives it: no video clock moves the score.
//!
//! The browser version plays it in YouTube's own embedded player (`web/youtube.js`), in a
//! floating Video window that can be moved, resized and hidden. On the desktop the same
//! window is drawn and the picture is the host's video player laid over it
//! ([`VideoPlayer`]: the browser's iframe, the GTK host's WebKitGTK view, the Windows/macOS
//! system web view); where no player is installed the window says so. The recording, the
//! video or the song's own tracks is heard, one at a time (`MediaState::heard`).

use egui::Color32;
use egui::{Align2, FontId, Margin, Pos2, Rect, RichText, Vec2, pos2, vec2};
use gscore_edit::Command;

use super::GuitarScoreApp;
use super::icons::{self, Icon};
use super::media::{MediaState, VideoLink, offset_for_pin};
use super::practice::VideoRoom;
use super::style;
use super::video_player::{VideoPlayer, VideoStatus};

/// The Video window's first size (its picture, 16:9, under the title bar).
const FIRST_SIZE: Vec2 = vec2(480.0, 270.0);
/// The smallest picture.
const MIN_SIZE: Vec2 = vec2(240.0, 135.0);
/// The practice view's small video: half the screen's width, within these (YouTube's
/// player wants 200 points at the least).
const MINI_WIDTH: (f32, f32) = (200.0, 320.0);
/// The grip above the practice view's video, that moves it.
const MINI_GRIP: f32 = 16.0;
/// Its frame's margin a side, and what the frame takes in all (with its 1 px border).
const MINI_MARGIN: i8 = 3;
const MINI_FRAME: f32 = 2.0 * (MINI_MARGIN as f32 + 1.0);
/// How far the practice view's video stays from the controls.
const MINI_GAP: f32 = 12.0;
/// How far outside the practice view's video frame its edges can be grabbed to resize it
/// (the picture inside is the player's and takes the pointer itself).
const MINI_EDGE: f32 = 6.0;
/// A floating window's frame, top and bottom together (its border is 1 px a side).
const FRAME_HEIGHT: f32 = 2.0;
/// One frame at 30 fps, for the video's frame stepping.
pub(super) const FRAME_MICROS: i64 = 1_000_000 / 30;
/// How far the left and right arrows seek, as in YouTube.
const SEEK_MICROS: i64 = 5_000_000;
/// How far `j` and `l` jump, as in YouTube.
pub(super) const SEEK_JUMP_MICROS: i64 = 10_000_000;
/// The score is moved to the video when they are further apart than this.
const DRIFT_MICROS: i64 = 250_000;
/// A score that moved this much more (or less) than its clock between two frames
/// jumped (a loop, a click): the video follows it.
const JUMP_MICROS: i64 = 400_000;
/// After the video is moved, it is left alone for this long (seconds) while it loads.
const SETTLE: f64 = 1.0;
/// A paused video this close to where the score is plays on in place: a seek would make
/// YouTube load again.
const IN_PLACE_MICROS: i64 = 150_000;

/// The video's one offset, as the Video pane shows it.
pub(super) fn offset_text(micros: i64) -> String {
    let seconds = micros as f64 / 1_000_000.0;
    if micros == 0 {
        "offset 0.00 s".to_owned()
    } else {
        format!("offset {seconds:+.2} s")
    }
}

/// The floating Video window's picture size: all the room the control rows leave in the
/// window's bottom-up layout. It never goes negative, so a window shrunk to its smallest
/// size keeps the control rows visible instead of letting the picture cover them. Its
/// height is whole points: a fraction left over from the window's rounding would make the
/// content a hair taller than the window, which the window grows to hold, frame after frame.
fn window_picture_size(room: Vec2) -> Vec2 {
    vec2(room.x.max(0.0), room.y.max(0.0).floor())
}

/// How a choice of videos names the song's video `index`: its title once known, else its
/// link.
pub(super) fn video_name(index: usize, video: &VideoLink) -> String {
    let name = if video.title.is_empty() {
        format!("youtu.be/{}", video.video)
    } else {
        video.title.clone()
    };
    format!("{}. {name}", index.saturating_add(1))
}

/// A list to choose the video from, `width` wide, when the song has more than one; the
/// index chosen.
pub(super) fn video_picker(ui: &mut egui::Ui, state: &MediaState, width: f32) -> Option<usize> {
    if state.videos.len() < 2 {
        return None;
    }
    let mut chosen = None;
    let current = state
        .videos
        .get(state.active_video)
        .map(|video| video_name(state.active_video, video))
        .unwrap_or_default();
    ui.horizontal(|ui| {
        ui.label("Video");
        let combo = egui::ComboBox::from_id_salt("video choice")
            .selected_text(current)
            .width((width - 60.0).max(80.0))
            .truncate()
            .show_ui(ui, |ui| {
                for (index, video) in state.videos.iter().enumerate() {
                    let selected = index == state.active_video;
                    if ui
                        .selectable_label(selected, video_name(index, video))
                        .clicked()
                        && !selected
                    {
                        chosen = Some(index);
                    }
                }
            });
        ui.ctx().accesskit_node_builder(combo.response.id, |node| {
            node.set_label("Choose the video");
        });
    });
    ui.add_space(4.0);
    chosen
}

/// A button whose menu chooses the video, when the song has more than one; the index
/// chosen.
fn video_menu(ui: &mut egui::Ui, state: &MediaState) -> Option<usize> {
    if state.videos.len() < 2 {
        return None;
    }
    let response = icons::toolbar_button(
        ui,
        Icon::Video,
        "Choose the video",
        "Choose which of the song's videos plays (each keeps its own offset)",
    );
    let mut chosen = None;
    egui::Popup::menu(&response).show(|ui| {
        for (index, video) in state.videos.iter().enumerate() {
            let selected = index == state.active_video;
            if ui
                .selectable_label(selected, video_name(index, video))
                .clicked()
                && !selected
            {
                chosen = Some(index);
            }
        }
    });
    chosen
}

/// One row of controls in a bottom-up layout, laid out at the height it measured the
/// frame before. `ui.horizontal` starts a row at the interaction height and grows it
/// downward when a widget is taller (the volume slider with its value box), so in a
/// bottom-up layout the row would hang below the window's content. The window's resize
/// then grew to hold it, the picture took the new room, and the row hung below again: the
/// window crept taller on every frame.
fn bottom_up_row<R>(ui: &mut egui::Ui, id_salt: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let id = ui.scope_id().with(("bottom_up_row", id_salt));
    let height = ui
        .data(|data| data.get_temp::<f32>(id))
        .unwrap_or(ui.spacing().interact_size.y);
    let row = ui.allocate_ui_with_layout(
        vec2(ui.available_width(), height),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            // The slider lays out a row of its own, which starts at this height too.
            ui.spacing_mut().interact_size.y = height;
            add(ui)
        },
    );
    let measured = row.response.rect.height();
    if (measured - height).abs() > 0.1 {
        ui.data_mut(|data| data.insert_temp(id, measured));
        ui.ctx().request_repaint();
    }
    row.inner
}

/// Whether an open tooltip lies over `rect`, the native picture's place. egui draws its
/// tooltips in the same GL area as the rest of the app, and the video view lies over that
/// area, so the view steps aside while a tooltip needs the room: the tooltip stays readable
/// instead of vanishing behind the video.
fn tooltip_covers(ctx: &egui::Context, rect: Rect) -> bool {
    ctx.memory(|memory| {
        memory.areas().visible_layer_ids().into_iter().any(|layer| {
            layer.order == egui::Order::Tooltip
                && memory
                    .area_rect(layer.id)
                    .is_some_and(|tooltip| tooltip.intersects(rect))
        })
    })
}

/// What the Video window says when this window backend has no web view.
pub(super) fn missing_web_view_text() -> &'static str {
    #[cfg(target_os = "linux")]
    return "The video needs a web view.\nLinux: GTK 4 and WebKitGTK 6.0.\n\
            The recording or the song plays instead.";
    #[cfg(target_os = "windows")]
    return "The video needs a web view.\nWindows: the WebView2 Runtime.\n\
            The recording or the song plays instead.";
    #[cfg(target_os = "macos")]
    return "The video needs a web view.\nmacOS: system WebKit.\n\
            The recording or the song plays instead.";
    #[cfg(target_arch = "wasm32")]
    return "The video needs a web view.\nThis browser cannot show the video.\n\
            The recording or the song plays instead.";
    #[cfg(not(any(
        target_os = "linux",
        target_os = "windows",
        target_os = "macos",
        target_arch = "wasm32"
    )))]
    return "The video needs a web view.\nThe recording or the song plays instead.";
}

/// The Video window and the link dialog.
#[derive(Debug)]
pub(super) struct VideoView {
    /// The window's top left corner (set once it is first shown).
    pos: Option<Pos2>,
    /// The picture's size, as dragged.
    size: Option<Vec2>,
    /// Where the window was last drawn (a click there leaves the sync strip's keys alone).
    pub(super) window: Option<Rect>,
    /// The window's egui layer while shown: the native picture hides while another window
    /// (Settings, a dialog) is above it.
    pub(super) layer: Option<egui::LayerId>,
    /// The Video window has the keyboard (a press inside it gave it; a press elsewhere
    /// takes it), for the egui shortcuts the YouTube page does not see.
    pub(super) keys: bool,
    /// The volume while the arrow keys change it, before it is written to the song.
    pub(super) key_volume: Option<f32>,
    /// The window was closed: the strip's button shows it again.
    pub(super) hidden: bool,
    /// The tab `hidden` belongs to (each tab keeps its own, see `media_follow`).
    pub(super) tab: Option<super::tab::TabId>,
    /// What `hidden` was set to when the video's sound opened or closed the window: silent
    /// again, the window closes again. `None` once it was opened or closed by hand.
    pub(super) by_sound: Option<bool>,
    /// The song's levels let the video be heard at the last look.
    pub(super) heard: bool,
    /// The Sync Video window, while it is open (it has the picture then).
    pub(super) sync: Option<super::media_video_sync::VideoSync>,
    /// Whether the Sync Video window's Pause returns the video to where Play started it.
    pub(super) sync_back_on_pause: bool,
    /// The link dialog's text, while it is open.
    link_text: Option<String>,
    /// Why the text is not a video, after Link was pressed.
    link_problem: Option<String>,
    /// The field was given the keys (once, when the dialog opened).
    link_focused: bool,
    /// The dialog's offset, in microseconds (edited in whole tenths of a second).
    link_offset: i64,
    /// The clock coupling.
    follow: Follow,
    /// Whether the video sits at the right of the grid (the default) or floats.
    pub(super) docked: bool,
    /// The dock's width after the user dragged the splitter; `None` uses the default.
    pub(super) dock_width: Option<f32>,
    /// Where the docked pane drew the picture this frame; `None` when the video floats or
    /// the grid is hidden.
    pub(super) dock_picture: Option<Rect>,
    /// The pane the dock drew in this frame (what its picture must stay inside).
    pub(super) dock_clip: Option<Rect>,
    /// The host's player (the browser's iframe or the GTK host's WebKit view); `None` when
    /// this window backend has no web view.
    pub(super) player: Option<Box<dyn VideoPlayer>>,
    /// The video id the player last loaded. A hidden window still unloads another song's
    /// video, so its sound cannot linger.
    shown_id: Option<String>,
    /// Whether the picture was shown at the last frame. While it is hidden (the window was
    /// closed, or a window or tooltip covers it) the page keeps playing for its sound, but
    /// its report is not trusted for drift: a host may stop polling a hidden page, and
    /// correcting drift from an old report is heard as a stutter.
    pub(super) picture_shown: bool,
    /// The picture was shown again at this frame, after being hidden: the platform may
    /// have paused it while it was not visible, so it is caught up once (see
    /// [`GuitarScoreApp::follow_video`]).
    pub(super) revealed: bool,
}

impl Default for VideoView {
    // Not derivable: the browser installs its page player by default, a desktop host
    // installs one later (or has none).
    #[allow(clippy::derivable_impls)]
    fn default() -> Self {
        Self {
            pos: None,
            size: None,
            window: None,
            layer: None,
            keys: false,
            key_volume: None,
            hidden: false,
            tab: None,
            by_sound: None,
            heard: false,
            sync: None,
            sync_back_on_pause: true,
            link_text: None,
            link_problem: None,
            link_focused: false,
            link_offset: 0,
            follow: Follow::default(),
            docked: true,
            dock_width: None,
            dock_picture: None,
            dock_clip: None,
            // The browser's page always has its player (`web/youtube.js`); a desktop host
            // installs one with `GuitarScoreApp::set_video_player` when it can.
            #[cfg(target_arch = "wasm32")]
            player: Some(Box::new(player::Player)),
            #[cfg(not(target_arch = "wasm32"))]
            player: None,
            shown_id: None,
            picture_shown: false,
            revealed: false,
        }
    }
}

/// What the practice view plays: the score's own sound, the recording or the video's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HeardSource {
    Score,
    Audio,
    Video,
}

impl VideoView {
    /// Whether the installed player (if any) can show a video.
    pub(super) fn available(&self) -> bool {
        self.player
            .as_ref()
            .is_some_and(|player| player.available())
    }

    /// Whether the player has loaded the video `id`.
    pub(super) fn loaded(&self, id: &str) -> bool {
        self.shown_id.as_deref() == Some(id)
    }
}

/// The YouTube video id in `text`: a watch, short, embed or youtu.be link, or the bare id.
pub(super) fn video_id(text: &str) -> Option<String> {
    let text = text.trim();
    let is_id = |id: &str| {
        id.len() == 11
            && id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    };
    if is_id(text) {
        return Some(text.to_owned());
    }
    for marker in ["v=", "youtu.be/", "/embed/", "/shorts/", "/live/"] {
        if let Some((_, rest)) = text.split_once(marker) {
            let id: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .collect();
            if is_id(&id) {
                return Some(id);
            }
        }
    }
    None
}

impl GuitarScoreApp {
    /// The open song's video, if it links one and play along is on.
    /// None in a diff or merge view, which plays no linked media.
    pub(super) fn linked_video(&self) -> Option<(String, MediaState)> {
        let tab = self.tabs.get(self.active).filter(|tab| tab.shows_media())?;
        let state = MediaState::of_song(tab.document.song())?;
        let id = state.active_video().map(|video| video.video.clone());
        if state.enabled {
            id.map(|id| (id, state))
        } else {
            None
        }
    }

    /// Whether the open song links a YouTube video (play along on or off); never in a diff
    /// or merge view.
    pub(super) fn links_video(&self) -> bool {
        self.tabs
            .get(self.active)
            .filter(|tab| tab.shows_media())
            .and_then(|tab| MediaState::of_song(tab.document.song()))
            .is_some_and(|state| state.has_video())
    }

    /// Whether the video pane (or window) is hidden (for tests and the automation channel).
    pub fn video_hidden(&self) -> bool {
        self.video.hidden
    }

    /// Where the docked video's picture is drawn this frame, if it is docked and shown.
    pub fn video_picture(&self) -> Option<Rect> {
        self.video.dock_picture
    }

    /// Opens the dialog that asks for the video's link (Sync Audio › Link YouTube
    /// Video…). A linked video comes back with its link and offset, to change them.
    pub(super) fn ask_for_video(&mut self) {
        let Some(document) = self.document() else {
            return;
        };
        let state = MediaState::of_song(document.song());
        if state
            .as_ref()
            .is_none_or(|state| state.source.is_none() && !state.has_video())
        {
            self.notice = Some(
                "Link a recording first: a video follows the recording's sync points.".to_owned(),
            );
            return;
        }
        let linked = state.as_ref().and_then(MediaState::active_video).cloned();
        let view = &mut self.video;
        view.link_problem = None;
        view.link_focused = false;
        view.link_offset = linked.as_ref().map_or(0, |video| video.offset_micros);
        view.link_text = Some(match linked {
            Some(video) => format!("https://youtu.be/{}", video.video),
            None => String::new(),
        });
    }

    /// Links the video `id` to the open song (one undo step), keeping its sync points and
    /// its recording, and shows it. A link already in the song takes the new offset and
    /// becomes active; a new one is added and made active.
    fn link_video(&mut self, id: String, offset_micros: i64) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let mut state = MediaState::of_song(tab.document.song()).unwrap_or_default();
        if let Some(index) = state.videos.iter().position(|video| video.video == id) {
            if let Some(video) = state.videos.get_mut(index) {
                video.offset_micros = offset_micros;
            }
            state.active_video = index;
        } else {
            let first_video = state.videos.is_empty();
            state.videos.push(VideoLink {
                video: id,
                title: String::new(),
                offset_micros,
            });
            state.active_video = state.videos.len().saturating_sub(1);
            // The video is what the user just linked: only it is heard (the score and the
            // recording are silent), as the strip's camera toggle would leave it. Clearing
            // the solo later brings the score back.
            if first_video {
                state.recording.muted = true;
                state.video_level.soloed = true;
            }
        }
        state.video_level.muted = false;
        state.song_muted = false;
        state.song_soloed = false;
        state.enabled = true;
        self.video.hidden = false;
        self.apply_command(
            Command::SetSongMedia {
                state: Some(state.to_json()),
            },
            false,
        );
    }

    /// The link dialog, while it is open.
    /// Makes the song's video `index` the one that plays (the score's sync stays; that
    /// video's offset applies), as one undo step.
    pub(super) fn choose_video(&mut self, index: usize) {
        let Some(mut media) = self.document().and_then(|d| MediaState::of_song(d.song())) else {
            return;
        };
        if index >= media.videos.len() || index == media.active_video {
            return;
        }
        media.active_video = index;
        self.video.follow = Follow::default();
        self.video.hidden = false;
        self.apply_command(
            Command::SetSongMedia {
                state: Some(media.to_json()),
            },
            false,
        );
    }

    pub(super) fn show_video_link_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut text) = self.video.link_text.take() else {
            return;
        };
        let state = self.document().and_then(|d| MediaState::of_song(d.song()));
        let videos = state
            .as_ref()
            .map(|state| state.videos.clone())
            .unwrap_or_default();
        let active = state.as_ref().map_or(0, |state| state.active_video);
        let mut choose: Option<usize> = None;
        let mut remove: Option<usize> = None;
        let title = "Link a YouTube Video";
        let mut close = false;
        let mut link = false;
        let mut use_current = false;
        let mut pos = Some(style::centered_window_pos(ctx, vec2(460.0, 230.0)));
        egui::Window::new(title)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .fixed_pos(pos.unwrap_or_default())
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                if style::window_title_bar(ui, title, &mut pos) {
                    close = true;
                }
                egui::Frame::new()
                    .inner_margin(Margin::symmetric(16, 12))
                    .show(ui, |ui| {
                        ui.set_width(440.0);
                        ui.label(
                            "Paste the video's link. The video plays beside the song's \
                             recording at one offset; Pin the Video Here in the sync strip sets \
                             that offset from where the video is now.",
                        );
                        // The song may keep several uploads of the same take: one is
                        // active, each has its own offset. Choosing one keeps the score's
                        // sync points; adding a new link is the field and button below.
                        if !videos.is_empty() {
                            ui.add_space(8.0);
                            ui.label(RichText::new("Videos in this song").strong());
                            for (index, video) in videos.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    let selected = index == active;
                                    let label = format!(
                                        "{}youtu.be/{}",
                                        if selected { "* " } else { "  " },
                                        video.video
                                    );
                                    let pick = ui.selectable_label(selected, label).on_hover_text(
                                        "Use this video (the score's sync stays; this link's \
                                             offset applies)",
                                    );
                                    ui.ctx().accesskit_node_builder(pick.id, |node| {
                                        node.set_label(format!(
                                            "Use video {}",
                                            index.saturating_add(1)
                                        ));
                                    });
                                    if pick.clicked() && !selected {
                                        choose = Some(index);
                                    }
                                    ui.label(
                                        RichText::new(offset_text(video.offset_micros))
                                            .small()
                                            .weak(),
                                    );
                                    let remove_button = ui
                                        .small_button("Remove")
                                        .on_hover_text("Remove this video from the song");
                                    ui.ctx().accesskit_node_builder(remove_button.id, |node| {
                                        node.set_label(format!(
                                            "Remove video {}",
                                            index.saturating_add(1)
                                        ));
                                    });
                                    if remove_button.clicked() {
                                        remove = Some(index);
                                    }
                                });
                            }
                        }
                        ui.add_space(6.0);
                        let field = ui.add(
                            egui::TextEdit::singleline(&mut text)
                                .hint_text("https://www.youtube.com/watch?v=…")
                                .desired_width(f32::INFINITY),
                        );
                        // The field has the keys when the dialog opens.
                        if !self.video.link_focused {
                            field.request_focus();
                            self.video.link_focused = true;
                        }
                        if (field.has_focus() || field.lost_focus())
                            && ui.input(|input| input.key_pressed(egui::Key::Enter))
                        {
                            link = true;
                        }
                        ui.add_space(6.0);
                        let limit = gscore_play::MAX_MEDIA_MICROS as f64 / 1e6;
                        let mut offset = self.video.link_offset as f64 / 1e6;
                        ui.horizontal(|ui| {
                            ui.label("Offset");
                            let field = ui.add(
                                egui::DragValue::new(&mut offset)
                                    .speed(0.05)
                                    .range(-limit..=limit)
                                    .suffix(" s")
                                    .fixed_decimals(2),
                            );
                            if field.changed() {
                                self.video.link_offset =
                                    (offset * 1e6).round().clamp(-limit * 1e6, limit * 1e6) as i64;
                            }
                            if field.has_focus()
                                && ui.input(|input| input.key_pressed(egui::Key::Enter))
                            {
                                link = true;
                            }
                            if ui
                                .button("Reset")
                                .on_hover_text("The video starts where the recording does")
                                .clicked()
                            {
                                self.video.link_offset = 0;
                            }
                            if ui
                                .button("Use current")
                                .on_hover_text(
                                    "Take the video's time where it is now and the recording's \
                                     current position as the offset",
                                )
                                .clicked()
                            {
                                use_current = true;
                            }
                        });
                        ui.label(
                            RichText::new(
                                "The video's time is the recording's time plus this offset. \
                                 YouTube plays it in its own player, ads included.",
                            )
                            .weak()
                            .small(),
                        );
                        if let Some(problem) = &self.video.link_problem {
                            ui.colored_label(ui.visuals().error_fg_color, problem);
                        }
                        ui.add_space(8.0);
                        let row = vec2(ui.available_width(), ui.spacing().interact_size.y);
                        let buttons = egui::Layout::right_to_left(egui::Align::Center);
                        ui.allocate_ui_with_layout(row, buttons, |ui| {
                            if ui
                                .add_enabled(!text.trim().is_empty(), egui::Button::new("Link"))
                                .clicked()
                            {
                                link = true;
                            }
                            if ui.button("Cancel").clicked() {
                                close = true;
                            }
                        });
                    });
            });
        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        if let Some(index) = choose {
            self.choose_video(index);
        }
        if let Some(index) = remove
            && let Some(mut media) = state.clone()
            && index < media.videos.len()
        {
            media.videos.remove(index);
            media.active_video = media.active_video.min(media.videos.len().saturating_sub(1));
            self.video.follow = Follow::default();
            self.apply_command(
                Command::SetSongMedia {
                    state: Some(media.to_json()),
                },
                false,
            );
        }
        if use_current && let Some(offset) = self.current_video_offset() {
            self.video.link_offset = offset;
        }
        if link {
            match video_id(&text) {
                Some(id) => {
                    self.link_video(id, self.video.link_offset);
                    return;
                }
                None => {
                    self.video.link_problem = Some("That is not a YouTube video link.".to_owned());
                }
            }
        }
        if !close {
            self.video.link_text = Some(text);
        }
    }

    /// Whether one of the app's own windows (or a dialog) is open: the Video window's
    /// native picture must stay behind every one of them.
    fn a_window_is_open(&self) -> bool {
        let tab = self.tabs.get(self.active);
        self.dialog.is_some()
            || self.settings_window.is_some()
            || self.shortcuts.is_some()
            || self.history.is_some()
            || self.score_views.is_some()
            || self.new_song_dialog.is_some()
            || self.save_template.is_some()
            || !self.midi_imports.is_empty()
            || self.stems.is_some()
            || self.track_colors.is_some()
            || self.share_dialog.is_some()
            || self.paste_around.is_some()
            || self.about.is_some()
            || self.logs.is_some()
            || self.tuner.is_some()
            || self.print_dialog.is_some()
            || self.transpose.is_some()
            || self.sound_chain.is_some()
            || self.plugin_list
            || self.reverb_bus_window.is_some()
            || self.compressor_bus_window.is_some()
            || self.chorus_bus_window.is_some()
            || self.master_chain_window.is_some()
            || self.recording_chain_window.is_some()
            || self.inbox.open
            || tab.is_some_and(|tab| {
                tab.track_window.is_some()
                    || tab.lane_point.is_some()
                    || tab.song_text.is_some()
                    || tab.track_panel.tuning_open()
                    || tab.edit_palette.staff.is_open()
            })
    }

    /// Whether one of the app's own windows or a dialog covers the Video window. The
    /// native picture sits above the egui drawing, so it must hide while something else is
    /// on top; the egui window underneath stays where it is.
    fn video_covered(&self, ctx: &egui::Context) -> bool {
        if self.a_window_is_open()
            || ctx.memory(|memory| memory.top_modal_layer().is_some())
            || egui::Popup::is_any_open(ctx)
            || self.tasks.dialog_open()
        {
            return true;
        }
        self.video
            .layer
            .is_some_and(|layer| ctx.top_layer_id() != Some(layer))
    }

    /// Whether a window or a dialog really covers the picture `rect`, as opposed to
    /// [`Self::video_covered`] (which also answers for the video's shortcuts, where any
    /// open window takes the keyboard). The native view only steps aside for something
    /// that would otherwise be drawn behind it: the notifications list at the window's top
    /// right must not hide a video docked at its bottom right.
    fn picture_covered(&self, ctx: &egui::Context, rect: Rect) -> bool {
        // A file dialog is the system's own window and may be placed over the app's.
        if self.tasks.dialog_open() {
            return true;
        }
        ctx.memory(|memory| {
            memory.areas().visible_layer_ids().into_iter().any(|layer| {
                Some(layer) != self.video.layer
                    && layer.order != egui::Order::Background
                    && memory
                        .area_rect(layer.id)
                        .is_some_and(|area| area.intersects(rect))
            })
        })
    }

    /// What the Video window's shortcuts do: `.` and `,` step one frame, `j` and `l` jump
    /// ten seconds, the left and right arrows seek five, and the up and down arrows change
    /// the volume. A repeated key acts too; the volume is written to the song once when its
    /// keys are released, so a held arrow is one undo step.
    pub(super) fn take_video_keys(&mut self, ctx: &egui::Context) {
        if !self.video_shown() {
            self.video.keys = false;
            return;
        }
        // A press in the window gives it the keyboard; a press anywhere else takes it
        // away. (The YouTube picture itself is the host's view, which has its own keys.)
        if ctx.input(|input| input.pointer.any_pressed()) {
            let inside = ctx
                .input(|input| input.pointer.interact_pos())
                .zip(self.video.window)
                .is_some_and(|(pos, rect)| rect.contains(pos));
            self.video.keys = inside;
        }
        if !self.video.keys {
            return;
        }
        if self.video_covered(ctx) || ctx.text_edit_focused() {
            self.video.keys = false;
            return;
        }
        let media = self
            .tabs
            .get(self.active)
            .and_then(|tab| MediaState::of_song(tab.document.song()));
        if media.is_none() {
            return;
        }
        let mut frame = 0_i64;
        let mut seek = 0_i64;
        let mut volume = 0_i32;
        ctx.input_mut(|input| {
            input.events.retain(|event| match event {
                egui::Event::Key {
                    key,
                    pressed,
                    repeat,
                    modifiers,
                    ..
                } if modifiers.is_none() => match *key {
                    egui::Key::Period => {
                        if *pressed && !*repeat {
                            frame = FRAME_MICROS;
                        }
                        false
                    }
                    egui::Key::Comma => {
                        if *pressed && !*repeat {
                            frame = -FRAME_MICROS;
                        }
                        false
                    }
                    egui::Key::J => {
                        if *pressed && !*repeat {
                            seek = -SEEK_JUMP_MICROS;
                        }
                        false
                    }
                    egui::Key::L => {
                        if *pressed && !*repeat {
                            seek = SEEK_JUMP_MICROS;
                        }
                        false
                    }
                    egui::Key::ArrowLeft => {
                        if *pressed && !*repeat {
                            seek = -SEEK_MICROS;
                        }
                        false
                    }
                    egui::Key::ArrowRight => {
                        if *pressed && !*repeat {
                            seek = SEEK_MICROS;
                        }
                        false
                    }
                    egui::Key::ArrowUp => {
                        if *pressed {
                            volume += 1;
                        }
                        false
                    }
                    egui::Key::ArrowDown => {
                        if *pressed {
                            volume -= 1;
                        }
                        false
                    }
                    _ => true,
                },
                _ => true,
            });
        });
        if frame != 0 {
            self.seek_video(frame);
        }
        if seek != 0 {
            self.seek_video(seek);
        }
        if volume != 0 {
            let current = self
                .video
                .key_volume
                .unwrap_or_else(|| media.as_ref().map_or(1.0, |state| state.video_level.volume));
            let next = (current + 0.05 * volume as f32).clamp(0.0, 1.0);
            self.video.key_volume = Some(next);
        }
        let held = ctx.input(|input| {
            input.key_down(egui::Key::ArrowUp) || input.key_down(egui::Key::ArrowDown)
        });
        if !held
            && let Some(volume) = self.video.key_volume.take()
            && let Some(mut state) = media
        {
            state.video_level.volume = volume;
            self.apply_command(
                Command::SetSongMedia {
                    state: Some(state.to_json()),
                },
                false,
            );
        }
    }

    /// Seeks the video `delta` microseconds from its time now (when it is ready).
    pub(super) fn seek_video(&mut self, delta: i64) {
        let Some(player) = self.video.player.as_mut() else {
            return;
        };
        let status = player.status();
        if status.ready {
            player.seek(status.micros.saturating_add(delta).max(0));
        } else {
            self.notice = Some("The video is not ready yet: wait for it to load.".to_owned());
        }
    }

    /// Plays or pauses the video itself (while the score is not playing), never the score.
    fn toggle_video_playback(&mut self) {
        let Some(player) = self.video.player.as_mut() else {
            return;
        };
        let status = player.status();
        if status.playing() {
            player.call("pause", &[]);
        } else {
            player.call("play", &[]);
        }
    }

    /// Re-couples the video to the score and pauses it; starting the score plays it where
    /// the score is, and Stop leaves it still. While the score is paused or stopped the
    /// video is the user's: the frame buttons and YouTube's own controls search it without
    /// the score pulling it back.
    pub(super) fn recouple_video(&mut self) {
        self.video.follow.reset();
        if let Some(player) = self.video.player.as_mut() {
            player.call("pause", &[]);
        }
    }

    /// The floating Video window and the recording-time to video coupling, once a frame
    /// (after the other windows).
    pub(super) fn show_video(&mut self, ctx: &egui::Context) {
        // The rows or the window may have changed this frame: the score's time first, so
        // the video is driven by it.
        self.sync_media_follow();
        let Some((id, state)) = self.linked_video() else {
            if let Some(player) = self.video.player.as_mut() {
                player.remove();
            }
            self.video.shown_id = None;
            self.video.key_volume = None;
            self.video.keys = false;
            self.video.picture_shown = false;
            self.video.revealed = false;
            self.video.follow = Follow::default();
            return;
        };
        let picture = if self.video.sync.is_some() {
            self.video_sync_window(ctx, &state)
        } else if !self.video_shown() {
            self.video.keys = false;
            self.video.layer = None;
            None
        } else if self.practice_songs_shown() {
            // The start over the song covers the practice view: the video steps aside.
            self.video.keys = false;
            self.video.layer = None;
            None
        } else if let Some(rect) = self.video.dock_picture {
            // The grid panel's right pane drew the picture; its controls are egui and sit
            // under it, so their tooltips open below it, beside the native view.
            self.video.window = Some(rect);
            self.video.layer = None;
            Some(rect)
        } else if let Some(room) = self.practice.video_room.take() {
            self.video_mini(ctx, &room)
        } else {
            self.video_window(ctx, &state)
        };
        // The native picture (the browser's iframe or the GTK host's WebKit view) sits
        // above the egui drawing, so it must hide while a window or a tooltip actually
        // covers the Video window (Settings, a question, the notifications list, a menu),
        // and while a tooltip needs the room: the tooltip then shows over the black picture
        // instead of disappearing behind the video. The score and the window stay visible
        // underneath; the video comes back when the dialog or the tooltip closes. The page
        // itself is kept loaded and playing throughout: only its picture steps aside.
        let picture = match picture {
            Some(rect) if self.picture_covered(ctx, rect) || tooltip_covers(ctx, rect) => None,
            // The native view is not clipped by egui: a picture that is not wholly inside
            // the app and its window (or the dock's pane) would show outside them. That
            // happens for a frame while a window opens or moves into place, so the view
            // waits until the picture fits.
            Some(rect) if !self.picture_fits(ctx, rect) => {
                ctx.request_repaint();
                None
            }
            picture => picture,
        };
        let shown_now = picture.is_some();
        self.video.revealed = shown_now && !self.video.picture_shown;
        self.video.picture_shown = shown_now;
        // The player changes outside egui (its time, an ad, its own buttons): look again
        // ten times a second while the picture is shown. A hidden picture is still polled
        // by the players that can, but the driver does not correct its drift from a report
        // that may be old (see `follow_video`).
        match picture {
            Some(rect) => {
                if let Some(player) = self.video.player.as_mut() {
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                    player.set_pixels_per_point(ctx.pixels_per_point());
                    player.show(&id, rect, ctx.zoom_factor());
                    self.video.shown_id = Some(id);
                }
            }
            None => {
                // A hidden window keeps its own video's sound, but another song's video
                // must not linger: unload a different id until the window is shown again.
                if self
                    .video
                    .shown_id
                    .as_deref()
                    .is_some_and(|shown| shown != id)
                {
                    if let Some(player) = self.video.player.as_mut() {
                        player.remove();
                    }
                    self.video.shown_id = None;
                }
                if let Some(player) = self.video.player.as_mut() {
                    player.hide();
                }
            }
        }
        // The window may have changed the media state this frame (a pin, the volume, what
        // is heard): drive the video with the new offset, not the one read before the
        // controls ran. A pin would otherwise seek the chosen frame back to the old place.
        if let Some((_, state)) = self.linked_video() {
            self.follow_video(ctx, &state);
        }
    }

    /// Whether the native picture `rect` lies inside the app's content area and inside the
    /// floating window or the dock's pane that holds it.
    fn picture_fits(&self, ctx: &egui::Context, rect: Rect) -> bool {
        let inside = |outer: Rect| outer.expand(0.5).contains_rect(rect);
        inside(ctx.content_rect())
            && self.video.window.is_none_or(inside)
            && self.video.dock_clip.is_none_or(inside)
    }

    /// The practice view's small video: the picture, in the score's bottom right corner or
    /// where it was dragged by the slim grip above it (the picture itself is the player's:
    /// a touch there goes to YouTube). It never lies over the controls: it moves aside or
    /// shrinks for them, waits unseen while they leave it no room, and returns to its
    /// place when they are put away ([`mini_place`]). The drawer shows
    /// and minimizes it and chooses what is heard; the player plays the song and the
    /// video follows.
    fn video_mini(&mut self, ctx: &egui::Context, room: &VideoRoom) -> Option<Rect> {
        let screen = ctx.content_rect();
        let largest = mini_largest_width(screen);
        let width = self
            .practice
            .video_width
            .unwrap_or_else(|| (screen.width() * 0.5).clamp(MINI_WIDTH.0, MINI_WIDTH.1))
            .min(largest)
            .max(MINI_WIDTH.0.min(largest))
            .floor();
        let Some((width, place)) = mini_place(width, self.practice.video_pos, room) else {
            self.video.keys = false;
            self.video.layer = None;
            self.video.window = None;
            return None;
        };
        let picture_size = vec2(width, (width * 9.0 / 16.0).floor());
        let mut resized: Option<(Vec2, Vec2)> = None;
        let tokens = style::context_tokens(ctx);
        let video_error = self.video.player.as_mut().and_then(|player| {
            let status = player.status();
            (!status.error.is_empty()).then_some(status.error)
        });
        let mut picture = None;
        let mut dragged = None;
        let shown = egui::Area::new(egui::Id::unique("practice_video"))
            .fixed_pos(place)
            .constrain(true)
            .show(ctx, |ui| {
                let frame = egui::Frame::new()
                    .fill(tokens.chrome)
                    .stroke(egui::Stroke::new(1.0, tokens.line))
                    .corner_radius(8.0)
                    .inner_margin(Margin::same(MINI_MARGIN))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let (grip, grip_response) = ui.allocate_exact_size(
                            vec2(picture_size.x, MINI_GRIP),
                            egui::Sense::drag(),
                        );
                        grip_response.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, true, "Move the video")
                        });
                        if grip_response.hovered() || grip_response.dragged() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                        }
                        ui.painter().rect_filled(
                            Rect::from_center_size(grip.center(), vec2(28.0, 4.0)),
                            2.0,
                            tokens.line,
                        );
                        if grip_response.dragged() {
                            dragged = Some(grip_response.drag_delta());
                        }
                        let (rect, _) = ui.allocate_exact_size(picture_size, egui::Sense::hover());
                        ui.painter().rect_filled(rect, 5.0, Color32::BLACK);
                        if let Some(error) = &video_error {
                            ui.painter().text(
                                rect.center(),
                                Align2::CENTER_CENTER,
                                error,
                                FontId::proportional(12.0),
                                Color32::LIGHT_GRAY,
                            );
                        }
                        picture = Some(rect);
                    });
                resized = mini_resize_edges(ui, frame.response.rect);
            });
        self.video.layer = Some(shown.response.layer_id);
        self.video.window = Some(shown.response.rect);
        if let Some((side, delta)) = resized {
            // The picture keeps its 16:9 shape: the larger of the two changes asked for
            // decides its width, and the corner or edge across from the one dragged stays.
            let outer = shown.response.rect;
            let wider = side.x * delta.x;
            let taller = side.y * delta.y * 16.0 / 9.0;
            let change = if wider.abs() >= taller.abs() {
                wider
            } else {
                taller
            };
            let new_width = (width + change).clamp(MINI_WIDTH.0.min(largest), largest);
            let grown = vec2(
                new_width - width,
                ((new_width - width) * 9.0 / 16.0).floor(),
            );
            let size = outer.size() + grown;
            let left = if side.x < 0.0 {
                outer.right() - size.x
            } else {
                outer.left()
            };
            let top = if side.y < 0.0 {
                outer.bottom() - size.y
            } else {
                outer.top()
            };
            self.practice.video_width = Some(new_width);
            self.practice.video_pos = Some(pos2(left, top));
            ctx.request_repaint();
        } else if let Some(delta) = dragged {
            // From where it is shown (which may be aside of the controls), by the drag.
            self.practice.video_pos = Some(shown.response.rect.min + delta);
            ctx.request_repaint();
        }
        picture
    }

    /// The open song's recording and video, if it links either (play along on or off); none in
    /// a diff or merge view.
    pub(super) fn linked_media(&self) -> Option<MediaState> {
        let tab = self.tabs.get(self.active).filter(|tab| tab.shows_media())?;
        let state = MediaState::of_song(tab.document.song())?;
        (state.source.is_some() || state.has_video()).then_some(state)
    }

    /// Hears only `source`, ending any solo: the practice drawer's sound choice. Nothing
    /// changes in a song that links neither a recording nor a video.
    pub(super) fn hear_only(&mut self, source: HeardSource) {
        let Some(state) = self.linked_media() else {
            return;
        };
        let mut next = state.clone();
        // The score alone needs nothing of the play along, the others do.
        next.enabled |= source != HeardSource::Score;
        next.recording.soloed = false;
        next.video_level.soloed = false;
        next.song_soloed = false;
        // Only what is linked: a video added later is not to start silent.
        if next.source.is_some() {
            next.recording.muted = source != HeardSource::Audio;
        }
        if next.has_video() {
            next.video_level.muted = source != HeardSource::Video;
        }
        next.song_muted = source != HeardSource::Score;
        if next != state {
            self.apply_command(
                Command::SetSongMedia {
                    state: Some(next.to_json()),
                },
                false,
            );
        }
    }

    /// The floating Video window: the picture, then the controls below it, so their
    /// tooltips open outside the native video, not behind it. While the score is not
    /// playing the video is the user's: Play/Pause and the frame buttons search it
    /// without moving the score.
    fn video_window(&mut self, ctx: &egui::Context, state: &MediaState) -> Option<Rect> {
        let rows = 32.0;
        // Outside the picture: the title bar and the frame's stroke. A window's minimum and
        // default sizes are its whole footprint, so both must be counted or the picture
        // they leave for would push the controls out of the window.
        let chrome = super::title_bar::TITLE_BAR_HEIGHT + FRAME_HEIGHT;
        let player_available = self.video.available();
        let size = self.video.size.unwrap_or(FIRST_SIZE);
        let screen = ctx.content_rect();
        let pos = *self
            .video
            .pos
            .get_or_insert_with(|| pos2(screen.right() - size.x - 24.0, screen.top() + 120.0));
        let title = "Video";
        let mut closed = false;
        let mut picture = None;
        let mut moved = self.video.pos;
        let mut write: Option<MediaState> = None;
        let mut gain = None;
        let mut seek_step: Option<i64> = None;
        let mut play_pause = false;
        let mut video_play = false;
        let mut pin_here = false;
        let mut open_sync = false;
        let mut chosen = None;
        let mut dock_here = false;
        let mut volume = self.video.key_volume.unwrap_or(state.video_level.volume) * 100.0;
        let mut volume_done = false;
        let score_playing = self.playback.state() == gscore_play::PlayState::Playing;
        let (video_playing, video_error) =
            self.video.player.as_mut().map_or((false, None), |player| {
                let status = player.status();
                (
                    status.playing(),
                    (!status.error.is_empty()).then_some(status.error),
                )
            });
        let video = &mut self.video;
        let shown = egui::Window::new(title)
            .title_bar(false)
            .collapsible(false)
            .resizable(true)
            .min_size(MIN_SIZE + vec2(0.0, rows + chrome))
            .default_size(size + vec2(0.0, rows + chrome))
            .current_pos(pos)
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                if style::window_title_bar_with(ui, title, &mut moved, |ui| {
                    if let Some(index) = video_menu(ui, state) {
                        chosen = Some(index);
                    }
                }) {
                    closed = true;
                }
                // Bottom-up: the control rows take their real height first, then
                // the picture takes whatever room is left. The content is then exactly
                // the window's size, so the picture can never overgrow the frame or sit
                // over the controls when the window is shrunk.
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                    bottom_up_row(ui, "controls", |ui| {
                        if icons::toolbar_button(
                            ui,
                            Icon::Back10,
                            "Back 10 seconds",
                            "Jump ten seconds back in the video (J)",
                        )
                        .clicked()
                        {
                            seek_step = Some(-SEEK_JUMP_MICROS);
                        }
                        if icons::toolbar_button(
                            ui,
                            Icon::PreviousBar,
                            "Previous frame",
                            "Step one frame back in the video (,), to place its picture exactly",
                        )
                        .clicked()
                        {
                            seek_step = Some(-FRAME_MICROS);
                        }
                        let (icon, label, tip) = if score_playing {
                            (
                                Icon::Pause,
                                "Pause",
                                "Pause the song; the video pauses with it",
                            )
                        } else if video_playing {
                            (
                                Icon::Pause,
                                "Pause",
                                "Pause the video (the score stays where it is)",
                            )
                        } else {
                            (
                                Icon::Play,
                                "Play",
                                "Play the video (the score stays where it is); the main Play \
                             starts the song and the video follows",
                            )
                        };
                        if icons::toolbar_button(ui, icon, label, tip).clicked() {
                            if score_playing {
                                play_pause = true;
                            } else {
                                video_play = true;
                            }
                        }
                        if icons::toolbar_button(
                            ui,
                            Icon::NextBar,
                            "Next frame",
                            "Step one frame forward in the video (.), to place its picture exactly",
                        )
                        .clicked()
                        {
                            seek_step = Some(FRAME_MICROS);
                        }
                        if icons::toolbar_button(
                            ui,
                            Icon::Forward10,
                            "Forward 10 seconds",
                            "Jump ten seconds forward in the video (L)",
                        )
                        .clicked()
                        {
                            seek_step = Some(SEEK_JUMP_MICROS);
                        }
                        if icons::toolbar_button(
                            ui,
                            Icon::VideoSync,
                            "Sync Video Here",
                            "Put the video's current frame at the score's current place, as one \
                         offset (one undo step). The video stays on this frame; play the \
                         score and it follows",
                        )
                        .clicked()
                        {
                            pin_here = true;
                        }
                        if icons::toolbar_button(
                            ui,
                            Icon::FilmStrip,
                            "Sync Video",
                            "Open Sync Video: the video large, searched frame by frame, its \
                             frame put at a bar and beat you name",
                        )
                        .clicked()
                        {
                            open_sync = true;
                        }
                        if icons::toolbar_button(
                            ui,
                            Icon::PanelRight,
                            "Dock the video",
                            "Dock the video at the right of the grid",
                        )
                        .clicked()
                        {
                            dock_here = true;
                        }
                        let slider = ui
                            .add(
                                egui::Slider::new(&mut volume, 0.0..=100.0)
                                    .suffix(" %")
                                    .fixed_decimals(0),
                            )
                            .on_hover_text("Volume");
                        ui.ctx().accesskit_node_builder(slider.id, |node| {
                            node.set_label("Volume");
                        });
                        if slider.changed() {
                            gain = Some(volume / 100.0);
                            video.key_volume = None;
                        }
                        if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
                            volume_done = true;
                        }
                        let mute = ui
                            .add(style::mute_button(state.video_level.muted))
                            .on_hover_text(if state.video_level.muted {
                                "Unmute"
                            } else {
                                "Mute"
                            });
                        ui.ctx().accesskit_node_builder(mute.id, |node| {
                            node.set_label(if state.video_level.muted {
                                "Unmute"
                            } else {
                                "Mute"
                            });
                        });
                        if mute.clicked() {
                            let mut next = state.clone();
                            next.video_level.muted = !state.video_level.muted;
                            write = Some(next);
                        }
                    });
                    // The picture takes the room the control rows leave (they are laid out
                    // first, bottom-up), and never more: shrunk small, the window keeps the
                    // rows visible instead of letting the picture cover them.
                    let room = ui.available_size();
                    let picture_size = window_picture_size(room);
                    let (rect, _) = ui.allocate_exact_size(picture_size, egui::Sense::hover());
                    ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
                    if !player_available {
                        ui.painter().text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            missing_web_view_text(),
                            FontId::proportional(13.0),
                            Color32::LIGHT_GRAY,
                        );
                    } else if let Some(error) = &video_error {
                        ui.painter().text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            error,
                            FontId::proportional(13.0),
                            Color32::LIGHT_GRAY,
                        );
                    }
                    picture = Some(rect);
                });
            });
        video.layer = shown.as_ref().map(|shown| shown.response.layer_id);
        video.window = shown.map(|shown| shown.response.rect);
        video.pos = moved;
        if let Some(rect) = picture {
            video.size = Some(rect.size());
        }
        if closed {
            video.hidden = true;
            video.window = None;
            video.layer = None;
            video.keys = false;
            return None;
        }
        if let Some(delta) = seek_step {
            self.seek_video(delta);
        }
        if video_play {
            self.toggle_video_playback();
        }
        if pin_here {
            self.pin_video_here();
        }
        if open_sync {
            self.open_video_sync();
        }
        if let Some(index) = chosen {
            self.choose_video(index);
        }
        if play_pause {
            self.play_pause();
        }
        if dock_here {
            self.video.docked = true;
            self.video.hidden = false;
            self.view.show_track_grid = true;
        }
        if let Some(gain) = gain {
            self.playback.set_media_gain(gain);
        }
        if volume_done {
            let mut state = write.take().unwrap_or_else(|| state.clone());
            state.video_level.volume = volume / 100.0;
            write = Some(state);
        }
        if let Some(state) = write {
            self.apply_command(
                Command::SetSongMedia {
                    state: Some(state.to_json()),
                },
                false,
            );
        }
        picture
    }

    /// Whether the video sits in the grid panel's right side this frame.
    pub(super) fn docks_video(&self) -> bool {
        self.video.docked
            && self.view.show_track_grid
            && self.document().is_some()
            && self.video_shown()
            && self.linked_video().is_some()
    }

    /// Whether the video is shown: not hidden by the user, and not making room for the
    /// mixer (it comes back as it was with the grid).
    pub fn video_shown(&self) -> bool {
        !self.video.hidden && !self.mixer_on_screen()
    }

    /// The docked video pane: the picture, then one compact control row below it (so its
    /// tooltips open outside the native video instead of behind it). While the score is
    /// not playing the video is the user's: Play/Pause and the frame buttons search it
    /// without moving the score.
    pub(super) fn video_dock(&mut self, ui: &mut egui::Ui) {
        let Some((_, state)) = self.linked_video() else {
            return;
        };
        let player_available = self.video.available();
        let score_playing = self.playback.state() == gscore_play::PlayState::Playing;
        let (video_playing, video_error) =
            self.video.player.as_mut().map_or((false, None), |player| {
                let status = player.status();
                (
                    status.playing(),
                    (!status.error.is_empty()).then_some(status.error),
                )
            });
        let offset = state.active_video().map_or(0, |video| video.offset_micros);
        let mut seek_step: Option<i64> = None;
        let mut play_pause = false;
        let mut video_play = false;
        let mut pin_here = false;
        let mut open_sync = false;
        let mut chosen = None;
        let mut float_here = false;

        // One row below the picture: frame step, Play, Sync Video Here, the offset. The
        // strip's speaker keeps the volume and mute, so the pane stays short; its eye
        // shows or hides it. The picture stops above the panel's clip edge.
        let room = ui.available_rect_before_wrap();
        let bottom = room.bottom().min(ui.clip_rect().bottom());
        // Leave the control row its room, and never take more than the pane has: a short
        // pane shows a small picture with the controls, never a picture over them.
        let max_h = (bottom - room.top() - 36.0).max(0.0);
        let max_w = room.width().max(1.0);
        let (area, _) = ui.allocate_exact_size(vec2(max_w, max_h), egui::Sense::hover());
        // A 16:9 picture, centered in the pane: the native view fills it exactly, so the
        // picture is not letterboxed inside a differently shaped rectangle.
        let width = max_w.min(max_h * 16.0 / 9.0);
        let height = width * 9.0 / 16.0;
        let rect = Rect::from_center_size(area.center(), vec2(width, height));
        ui.painter().rect_filled(area, 0.0, Color32::BLACK);
        if !player_available {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                missing_web_view_text(),
                FontId::proportional(12.0),
                Color32::LIGHT_GRAY,
            );
        } else if self.video.sync.is_some() {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                "In Sync Video",
                FontId::proportional(12.0),
                Color32::LIGHT_GRAY,
            );
        } else if let Some(error) = &video_error {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                error,
                FontId::proportional(12.0),
                Color32::LIGHT_GRAY,
            );
        }
        // While Sync Video is open, the picture is there.
        if self.video.sync.is_none() {
            self.video.dock_picture = Some(rect);
            self.video.dock_clip = Some(ui.clip_rect().intersect(ui.max_rect()));
            self.video.window = Some(rect);
        }
        self.video.layer = None;

        // The row: -10 s, frame back, Play, frame forward, +10 s on the left; the offset,
        // Sync Video Here and Float on the right. The right side is laid out first, so a
        // narrow pane keeps Float and Sync reachable; the offset text gives way first.
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if icons::toolbar_button(
                ui,
                Icon::WindowRestore,
                "Float the video",
                "Undock the video into a floating window (drag it anywhere)",
            )
            .clicked()
            {
                float_here = true;
            }
            if icons::toolbar_button(
                ui,
                Icon::VideoSync,
                "Sync Video Here",
                "Put the video's current frame at the score's current place, as one offset \
                 (one undo step). The video stays on this frame; play the score and it \
                 follows",
            )
            .clicked()
            {
                pin_here = true;
            }
            if icons::toolbar_button(
                ui,
                Icon::FilmStrip,
                "Sync Video",
                "Open Sync Video: the video large, searched frame by frame, its frame put at \
                 a bar and beat you name",
            )
            .clicked()
            {
                open_sync = true;
            }
            if let Some(index) = video_menu(ui, &state) {
                chosen = Some(index);
            }
            let text = RichText::new(offset_text(offset)).small().weak();
            let galley = egui::WidgetText::from(text.clone()).into_galley(
                ui,
                Some(egui::TextWrapMode::Extend),
                f32::INFINITY,
                egui::TextStyle::Small,
            );
            let spacing = ui.spacing().item_spacing.x;
            let left = 5.0 * (icons::BUTTON.x + spacing);
            if ui.available_width() >= left + galley.size().x + spacing {
                ui.label(text);
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                if icons::toolbar_button(
                    ui,
                    Icon::Back10,
                    "Back 10 seconds",
                    "Jump ten seconds back in the video (J)",
                )
                .clicked()
                {
                    seek_step = Some(-SEEK_JUMP_MICROS);
                }
                if icons::toolbar_button(
                    ui,
                    Icon::PreviousBar,
                    "Previous frame",
                    "Step one frame back in the video (,), to place its picture exactly",
                )
                .clicked()
                {
                    seek_step = Some(-FRAME_MICROS);
                }
                let (icon, label, tip) = if score_playing {
                    (
                        Icon::Pause,
                        "Pause",
                        "Pause the song; the video pauses with it",
                    )
                } else if video_playing {
                    (
                        Icon::Pause,
                        "Pause",
                        "Pause the video (the score stays where it is)",
                    )
                } else {
                    (
                        Icon::Play,
                        "Play",
                        "Play the video (the score stays where it is); the main Play starts \
                         the song and the video follows",
                    )
                };
                if icons::toolbar_button(ui, icon, label, tip).clicked() {
                    if score_playing {
                        play_pause = true;
                    } else {
                        video_play = true;
                    }
                }
                if icons::toolbar_button(
                    ui,
                    Icon::NextBar,
                    "Next frame",
                    "Step one frame forward in the video (.), to place its picture exactly",
                )
                .clicked()
                {
                    seek_step = Some(FRAME_MICROS);
                }
                if icons::toolbar_button(
                    ui,
                    Icon::Forward10,
                    "Forward 10 seconds",
                    "Jump ten seconds forward in the video (L)",
                )
                .clicked()
                {
                    seek_step = Some(SEEK_JUMP_MICROS);
                }
            });
        });

        if let Some(delta) = seek_step {
            self.seek_video(delta);
        }
        if video_play {
            self.toggle_video_playback();
        }
        if pin_here {
            self.pin_video_here();
        }
        if open_sync {
            self.open_video_sync();
        }
        if let Some(index) = chosen {
            self.choose_video(index);
        }
        if play_pause {
            self.play_pause();
        }
        if float_here {
            self.video.docked = false;
            self.video.hidden = false;
            // The window is taller than its picture (title bar, control rows): start it
            // wholly inside the app, so its native picture never opens outside it.
            let screen = ui.ctx().content_rect();
            let extra = vec2(0.0, 100.0);
            let size = rect.size().min((screen.size() - extra).max(MIN_SIZE));
            let max_pos = (screen.max - size - extra).max(screen.min);
            self.video.pos = Some(rect.min.clamp(screen.min, max_pos));
            self.video.size = Some(size);
        }
    }

    /// The offset that pins the video where it is now to the recording's current time.
    fn current_video_offset(&mut self) -> Option<i64> {
        let status = self
            .video
            .player
            .as_mut()
            .map_or_else(VideoStatus::default, |player| player.status());
        if !status.ready {
            self.notice = Some("The video is not ready yet: wait for it to load.".to_owned());
            return None;
        }
        let state = self
            .tabs
            .get(self.active)
            .and_then(|tab| MediaState::of_song(tab.document.song()))?;
        let sequence = self.strip_sequence()?;
        let lead = state.lead() as i64;
        let recording = sequence.tempo.micros_at(self.playback.position()) as i64 - lead;
        Some(offset_for_pin(status.micros, recording))
    }

    /// Moves the video to where the recording's time (plus the offset) is now, as one
    /// offset (one undo step). The video must be ready.
    pub(super) fn pin_video_here(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let Some(state) = MediaState::of_song(tab.document.song()) else {
            return;
        };
        let Some(sequence) = self.strip_sequence() else {
            return;
        };
        // The score's place: its playback time, or the cursor while it is stopped.
        let Some(tick) = self.position_tick(&sequence) else {
            return;
        };
        let lead = state.lead() as i64;
        let recording = sequence.tempo.micros_at(tick) as i64 - lead;
        self.pin_video_at(recording);
    }

    /// Pins the video's current frame at `recording_micros` of the recording (the
    /// waveform's right-click place), as one offset (one undo step).
    pub(super) fn pin_video_at(&mut self, recording_micros: i64) {
        let Some(offset) = self.video_offset_at(recording_micros) else {
            return;
        };
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let Some(mut state) = MediaState::of_song(tab.document.song()) else {
            return;
        };
        let Some(video) = state.active_video_mut() else {
            return;
        };
        video.offset_micros = offset;
        self.apply_command(
            Command::SetSongMedia {
                state: Some(state.to_json()),
            },
            false,
        );
        // The video stays exactly on the frame it is showing. The follow clock starts
        // fresh, so the offset from before the pin cannot pull it back this frame; the next
        // frame drives it with the new offset, and while the score is not playing it is
        // left alone.
        self.video.follow = Follow::default();
        self.status = Some(
            "The video is pinned here: its time is the recording's time plus this offset \
             (one undo step). Play the score and the video follows."
                .to_owned(),
        );
    }

    /// The offset that puts the video's current frame at `recording_micros`.
    fn video_offset_at(&mut self, recording_micros: i64) -> Option<i64> {
        let status = self
            .video
            .player
            .as_mut()
            .map_or_else(VideoStatus::default, |player| player.status());
        if !status.ready {
            self.notice = Some("The video is not ready yet: wait for it to load.".to_owned());
            return None;
        }
        Some(offset_for_pin(status.micros, recording_micros))
    }
}

/// The clock coupling: the recording drives the video.
mod follow {
    use gscore_edit::Command;
    use gscore_play::PlayState;

    use super::super::GuitarScoreApp;
    use super::super::media::{MediaState, heard_playable, video_micros_at};
    use super::super::video_player::VideoStatus;

    /// The coupling's memory between frames.
    #[derive(Debug)]
    pub(super) struct Follow {
        /// The recording's time and the egui time at the last frame.
        last: Option<(i64, f64)>,
        /// The score's state at the last frame.
        last_state: Option<PlayState>,
        /// When the video was last moved (egui time), so it is left alone while it loads.
        moved_at: f64,
        /// The player was ready at the last frame: a page that just became ready is seeked
        /// to where the recording is while the score plays (playback may have started
        /// while it loaded).
        ready: bool,
        /// The player's problem, reported once.
        reported: String,
        /// How far ahead of the score a seek aims, in seconds: what the player was seen to
        /// lag after its seeks (it needs that long to start again, then plays that far
        /// behind). Learned from the drift each correction found, so it only grows by what
        /// is really missing and settles where the video is on the score.
        bias: f64,
        /// Whether a seek aims ahead by the learned bias. Only the browser's player
        /// has been seen to lag by it (about 0.7 s after every seek); the desktop's follows
        /// the score without it.
        pub(super) compensate: bool,
    }

    impl Follow {
        /// A drift correction found the video `lag_micros` (content time) behind the score
        /// (negative: ahead) once it had settled: the next seeks aim that much further.
        fn learn(&mut self, lag_micros: i64, speed: f32) {
            if !self.compensate {
                return;
            }
            let wall = lag_micros as f64 / 1e6 / f64::from(speed.max(0.1));
            self.bias = (self.bias + wall).clamp(0.0, MAX_BIAS);
        }

        /// How far ahead of the score a seek aims, in microseconds.
        fn ahead(&self, speed: f32) -> i64 {
            (self.bias * f64::from(speed) * 1e6) as i64
        }

        /// Forgets the coupling's state but keeps what was learned about the player.
        pub(super) fn reset(&mut self) {
            *self = Self {
                bias: self.bias,
                compensate: self.compensate,
                ..Self::default()
            };
        }
    }

    impl Default for Follow {
        fn default() -> Self {
            Self {
                last: None,
                last_state: None,
                moved_at: 0.0,
                ready: false,
                reported: String::new(),
                bias: 0.0,
                compensate: cfg!(target_arch = "wasm32"),
            }
        }
    }
    /// The furthest a seek aims ahead, in seconds.
    const MAX_BIAS: f64 = 2.5;

    impl GuitarScoreApp {
        /// The score and the video kept together: playback moves the video to the
        /// recording's time plus the offset. The video never moves the score.
        pub(super) fn follow_video(&mut self, ctx: &egui::Context, state: &MediaState) {
            let now = ctx.input(|input| input.time);
            let status = self
                .video
                .player
                .as_mut()
                .map_or_else(VideoStatus::default, |player| player.status());
            if !status.error.is_empty() && status.error != self.video.follow.reported {
                self.video.follow.reported = status.error.clone();
                self.notice = Some(format!("The video does not play: {}.", status.error));
            }
            // The player knows the video's title once it is ready; keep it in the link so
            // the Video row can name the song. One media command, merged with the link.
            if status.ready
                && !status.title.is_empty()
                && let Some(active) = state.active_video()
                && active.title != status.title
            {
                let mut next = state.clone();
                if let Some(video) = next.active_video_mut() {
                    video.title = status.title.chars().take(200).collect();
                }
                self.apply_command(
                    Command::SetSongMedia {
                        state: Some(next.to_json()),
                    },
                    true,
                );
            }
            // What is heard, by the same rule as the grid and the recording: while the
            // video cannot play (or the recording is not read) the score takes over, and a
            // Master mute stays.
            let video_ok = status.usable();
            let heard = heard_playable(state, self.loaded_recording().is_some(), video_ok);
            self.playback.set_heard(heard);
            let level = self.video.key_volume.unwrap_or(state.video_level.volume);
            let volume = if heard.video {
                f64::from(level) * 100.0
            } else {
                0.0
            };
            let speed = self.playback.speed();
            // The score's place as the strip shows it: the playback position, or the
            // cursor/clicked tick while the score is stopped (the same place pinning uses).
            // Computed before the player is borrowed, since it reads the document.
            let sequence = self.playback.sequence().cloned();
            let lead = state.lead() as i64;
            let offset = state.active_video().map_or(0, |video| video.offset_micros);
            let recording = sequence.as_ref().map(|sequence| {
                let tick = self
                    .position_tick(sequence)
                    .unwrap_or_else(|| self.playback.position());
                sequence.tempo.micros_at(tick) as i64 - lead
            });
            let desired = recording.and_then(|recording| video_micros_at(recording, offset));
            // No web view: nothing to drive; the recording or the song is heard above.
            let Some(player) = self.video.player.as_mut() else {
                return;
            };
            player.call("volume", &[volume]);
            player.call("rate", &[f64::from(speed)]);
            let video_plays = status.playing();
            let app_state = self.playback.state();
            // A page that just became ready is seeked to where the recording is while the
            // score plays: playback may have started while it loaded. While the score is
            // paused or stopped the video is the user's, so it is left where it is.
            let just_ready = status.ready && !self.video.follow.ready;
            self.video.follow.ready = status.ready;
            // The player is not ready yet: the seek happens when it is.
            if !status.ready {
                return;
            }
            // The app's speed drives; if YouTube cannot play exactly that rate, the drift
            // check below corrects the picture.
            let Some(recording) = recording else {
                return;
            };
            let follow = &mut self.video.follow;
            let started =
                app_state == PlayState::Playing && follow.last_state != Some(PlayState::Playing);
            let jumped = follow.last.is_some_and(|(micros, at)| {
                let expected = ((now - at) * 1e6 * f64::from(speed)) as i64;
                let moved = recording - micros;
                let expected = if app_state == PlayState::Playing {
                    expected
                } else {
                    0
                };
                (moved - expected).abs() > super::JUMP_MICROS
            });
            let was_playing = follow.last_state == Some(PlayState::Playing);
            let ahead = follow.ahead(speed);
            follow.last = Some((recording, now));
            follow.last_state = Some(app_state);
            // While the picture is hidden (the window was closed, or a window or tooltip
            // covers it) the page keeps playing for its sound, and its host may have stopped
            // polling it. Correcting drift from a report that is a second old would seek the
            // video again and again, which is heard as a stutter: here only the score's own
            // start, jump or pause moves the video, and never a reload.
            if !self.video.picture_shown {
                if app_state == PlayState::Playing {
                    match desired {
                        // Play pressed, a loop, a click, or a page that became ready while
                        // it was hidden: the video goes where the score is.
                        Some(desired) if started || jumped || just_ready => {
                            player.seek(desired + ahead);
                            player.call("play", &[]);
                            follow.moved_at = now;
                        }
                        // The recording is still before the video's start: hold it there.
                        None => {
                            if video_plays {
                                player.call("pause", &[]);
                                follow.moved_at = now;
                            }
                        }
                        Some(_) => {}
                    }
                } else if app_state == PlayState::Paused && was_playing && video_plays {
                    player.call("pause", &[]);
                }
                return;
            }
            // Shown again after a window or a tooltip hid the picture: a platform can pause
            // a video that is not visible. The page was never unloaded, so a seek is only
            // needed when the picture is off by more than a frame; a seek would make
            // YouTube load again, so an aligned video just plays on where it is.
            if self.video.revealed {
                follow.moved_at = now;
                if app_state == PlayState::Playing
                    && let Some(desired) = desired
                {
                    let off = status.micros.saturating_sub(desired).saturating_abs();
                    if !video_plays && off > super::FRAME_MICROS {
                        player.seek(desired + ahead);
                        player.call("play", &[]);
                        return;
                    }
                    if !video_plays {
                        player.call("play", &[]);
                        return;
                    }
                }
            }
            match app_state {
                PlayState::Playing => {
                    let Some(desired) = desired else {
                        // The recording is still before the video's start: hold it there.
                        if video_plays {
                            player.call("pause", &[]);
                            follow.moved_at = now;
                        }
                        return;
                    };
                    if started || jumped || just_ready {
                        // Play pressed in the app, a loop, a click, or a page that just became
                        // ready: the video goes where the score is. A paused video already
                        // there plays on in place (a seek would make YouTube load again).
                        let in_place = !video_plays
                            && (status.micros - desired).abs() <= super::IN_PLACE_MICROS;
                        if !in_place {
                            player.seek(desired + ahead);
                            follow.moved_at = now;
                        }
                        player.call("play", &[]);
                        return;
                    }
                    if !video_plays {
                        // An ad, buffering, or the player's own pause: playback drives, so
                        // ask it again once the last move has settled.
                        if now - follow.moved_at > super::SETTLE {
                            player.call("play", &[]);
                            follow.moved_at = now;
                        }
                        return;
                    }
                    if now - follow.moved_at > super::SETTLE
                        && (status.micros - desired).abs() > super::DRIFT_MICROS
                    {
                        // Settled and still off: aim further by what is missing, so the
                        // next seek lands on the score (the player's start delay).
                        follow.learn(desired - status.micros, speed);
                        player.seek(desired + follow.ahead(speed));
                        follow.moved_at = now;
                    }
                }
                PlayState::Paused => {
                    // Pausing the score pauses the video once. While it stays paused the
                    // video is the user's: YouTube's controls and the frame buttons search
                    // it, and the score does not pull it back or stop it again.
                    if was_playing && video_plays {
                        player.call("pause", &[]);
                    }
                }
                PlayState::Stopped => {
                    // The score is not moving: the video is free. Stop pauses it once
                    // (`recouple_video`); starting it afterwards searches it on its own.
                }
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::Follow;

        fn follow() -> Follow {
            Follow {
                compensate: true,
                ..Follow::default()
            }
        }

        #[test]
        fn a_seek_aims_ahead_by_the_lag_found_after_it_settled() {
            let mut follow = follow();
            assert_eq!(follow.ahead(1.0), 0, "nothing is known yet");
            follow.learn(700_000, 1.0);
            assert_eq!(follow.ahead(1.0), 700_000);
            assert_eq!(
                follow.ahead(2.0),
                1_400_000,
                "at double speed it is twice as far"
            );
            // A seek that overshot (the video is ahead) takes back what it added.
            follow.learn(-100_000, 1.0);
            assert_eq!(follow.ahead(1.0), 600_000);
            // It stays within bounds.
            follow.learn(-5_000_000, 1.0);
            assert_eq!(follow.ahead(1.0), 0);
            follow.learn(9_000_000, 1.0);
            assert_eq!(follow.ahead(1.0), 2_500_000);
        }

        #[test]
        fn the_desktop_player_is_not_compensated_and_a_reset_keeps_what_was_learned() {
            let mut desktop = Follow {
                compensate: false,
                ..Follow::default()
            };
            desktop.learn(700_000, 1.0);
            assert_eq!(desktop.ahead(1.0), 0);
            let mut follow = follow();
            follow.learn(700_000, 1.0);
            follow.reset();
            assert_eq!(follow.ahead(1.0), 700_000);
            assert!(follow.compensate);
        }
    }
}

use follow::Follow;

#[cfg(target_arch = "wasm32")]
mod player {
    //! The page's player (`globalThis.guitarscoreVideo`, `web/youtube.js`), in an element
    //! laid over the app's canvas where the floating Video window has its room.

    use egui::Rect;
    use js_sys::{Array, Function, Reflect};
    use wasm_bindgen::{JsCast, JsValue};

    use super::{VideoPlayer, VideoStatus};

    /// The page's player (it keeps its own state).
    #[derive(Debug, Default)]
    pub(in super::super) struct Player;

    /// Seconds to microseconds, with a hostile (NaN/infinite) value read as 0.
    fn micros(seconds: f64) -> i64 {
        if !seconds.is_finite() || seconds <= 0.0 {
            return 0;
        }
        (seconds * 1e6).round().min(i64::MAX as f64) as i64
    }

    impl Player {
        fn page() -> Option<JsValue> {
            let video = Reflect::get(&js_sys::global(), &"guitarscoreVideo".into()).ok()?;
            video.is_object().then_some(video)
        }

        fn js_call(name: &str, args: &[JsValue]) -> Option<JsValue> {
            let video = Self::page()?;
            let function = Reflect::get(&video, &name.into())
                .ok()?
                .dyn_into::<Function>()
                .ok()?;
            let args: Array = args.iter().collect();
            function.apply(&video, &args).ok()
        }
    }

    impl VideoPlayer for Player {
        fn available(&self) -> bool {
            true
        }

        /// Shows video `id` where `rect` is (in egui points, `zoom` to CSS pixels).
        fn show(&mut self, id: &str, rect: Rect, zoom: f32) {
            let css = |value: f32| JsValue::from_f64(f64::from(value * zoom));
            let _ = Self::js_call(
                "show",
                &[
                    JsValue::from_str(id),
                    css(rect.left()),
                    css(rect.top()),
                    css(rect.width()),
                    css(rect.height()),
                ],
            );
        }

        fn hide(&mut self) {
            let _ = Self::js_call("hide", &[]);
        }

        fn remove(&mut self) {
            let _ = Self::js_call("remove", &[]);
        }

        /// `play`, `pause`, `rate` or `volume` with its numbers.
        fn call(&mut self, name: &str, args: &[f64]) {
            let args: Vec<JsValue> = args.iter().map(|arg| JsValue::from_f64(*arg)).collect();
            let _ = Self::js_call(name, &args);
        }

        /// Moves the video to `micros` into it.
        fn seek(&mut self, micros: i64) {
            self.call("seek", &[micros.max(0) as f64 / 1e6]);
        }

        fn status(&mut self) -> VideoStatus {
            let fields = Self::js_call("status", &[])
                .map(|value| Array::from(&value))
                .unwrap_or_default();
            let number = |index: u32| fields.get(index).as_f64().unwrap_or(0.0);
            let rate = number(5);
            VideoStatus {
                ready: fields.get(0).as_bool().unwrap_or(false),
                state: fields.get(1).as_string().unwrap_or_default(),
                micros: micros(number(2)),
                duration_micros: micros(number(3)),
                error: fields.get(4).as_string().unwrap_or_default(),
                title: fields.get(6).as_string().unwrap_or_default(),
                rate: if rate.is_finite() && rate > 0.0 {
                    rate
                } else {
                    1.0
                },
            }
        }
    }
}

/// The widest the practice view's video may be on `screen`: it stays inside the screen with
/// a margin, its height too.
fn mini_largest_width(screen: Rect) -> f32 {
    let by_width = screen.width() - 24.0;
    let by_height = (screen.height() - 24.0 - MINI_GRIP) * 16.0 / 9.0;
    by_width.min(by_height).max(1.0)
}

/// The practice view's video with a picture `width` across, its frame and grip with it.
fn mini_outer(width: f32) -> Vec2 {
    vec2(
        width + MINI_FRAME,
        (width * 9.0 / 16.0).floor() + MINI_GRIP + MINI_FRAME,
    )
}

/// Where the practice view's video goes: its picture's width and its top left corner. It
/// is wanted `width` across at `pos` (`None`: the bottom right corner, above the controls
/// there); where that would lie over the controls it moves the shortest way beside them,
/// and shrinks as far as it must. `None`: not even the smallest picture has room.
fn mini_place(width: f32, pos: Option<Pos2>, room: &VideoRoom) -> Option<(f32, Pos2)> {
    let screen = room.screen;
    let taken: Vec<Rect> = room.taken.iter().map(|r| r.expand(MINI_GAP)).collect();
    let mut width = width;
    loop {
        let size = mini_outer(width);
        let wanted = pos.unwrap_or_else(|| screen.max - size - Vec2::splat(MINI_GAP));
        let wanted = wanted.min(screen.max - size).max(screen.min);
        let (mut across, mut down) = (vec![wanted.x], vec![wanted.y]);
        for rect in &taken {
            across.extend([rect.left() - size.x, rect.right()]);
            down.extend([rect.top() - size.y, rect.bottom()]);
        }
        let place = across
            .iter()
            .flat_map(|&x| down.iter().map(move |&y| pos2(x, y)))
            .filter(|&at| {
                let outer = Rect::from_min_size(at, size);
                // Beside is not over: a shared edge (and rounding there) is no overlap.
                screen.expand(0.5).contains_rect(outer)
                    && !taken
                        .iter()
                        .any(|rect| rect.shrink(0.5).intersect(outer).is_positive())
            })
            .min_by(|a, b| a.distance(wanted).total_cmp(&b.distance(wanted)));
        if let Some(place) = place {
            return Some((width, place));
        }
        if width <= MINI_WIDTH.0 {
            return None;
        }
        width = (width - 8.0).max(MINI_WIDTH.0);
    }
}

/// The resize zones along the outside of the practice view's video frame `outer`: its four
/// edges and four corners, each with its resize cursor. Returns the side dragged (-1, 0 or
/// 1 across and down) and how far, when one is.
fn mini_resize_edges(ui: &egui::Ui, outer: Rect) -> Option<(Vec2, Vec2)> {
    let band = MINI_EDGE;
    let corner = band * 2.0;
    let mut dragged = None;
    for (side, label) in [
        (
            vec2(-1.0, -1.0),
            "Resize the video from its top left corner",
        ),
        (
            vec2(1.0, -1.0),
            "Resize the video from its top right corner",
        ),
        (
            vec2(-1.0, 1.0),
            "Resize the video from its bottom left corner",
        ),
        (
            vec2(1.0, 1.0),
            "Resize the video from its bottom right corner",
        ),
        (vec2(-1.0, 0.0), "Resize the video from its left edge"),
        (vec2(1.0, 0.0), "Resize the video from its right edge"),
        (vec2(0.0, -1.0), "Resize the video from its top edge"),
        (vec2(0.0, 1.0), "Resize the video from its bottom edge"),
    ] {
        let span = |side: f32, low: f32, high: f32| match side {
            s if s < 0.0 => (low - band, low + corner - band),
            s if s > 0.0 => (high - corner + band, high + band),
            _ => (low + corner - band, high - corner + band),
        };
        // An edge is the band just outside the frame; a corner reaches along both edges.
        let across = |side: f32, low: f32, high: f32| match side {
            s if s < 0.0 => (low - band, low),
            s if s > 0.0 => (high, high + band),
            _ => (low, high),
        };
        let (x, y) = match (side.x != 0.0, side.y != 0.0) {
            (true, true) => (
                span(side.x, outer.left(), outer.right()),
                span(side.y, outer.top(), outer.bottom()),
            ),
            (true, false) => (
                across(side.x, outer.left(), outer.right()),
                span(0.0, outer.top(), outer.bottom()),
            ),
            _ => (
                span(0.0, outer.left(), outer.right()),
                across(side.y, outer.top(), outer.bottom()),
            ),
        };
        let rect = Rect::from_x_y_ranges(x.0..=x.1, y.0..=y.1);
        let response = ui.interact(
            rect,
            ui.scope_id().with(("practice_video_resize", label)),
            egui::Sense::drag(),
        );
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        if response.hovered() || response.dragged() {
            ui.ctx()
                .set_cursor_icon(match (side.x * side.y, side.x, side.y) {
                    (product, _, _) if product > 0.0 => egui::CursorIcon::ResizeNwSe,
                    (product, _, _) if product < 0.0 => egui::CursorIcon::ResizeNeSw,
                    (_, x, _) if x != 0.0 => egui::CursorIcon::ResizeHorizontal,
                    _ => egui::CursorIcon::ResizeVertical,
                });
        }
        if response.dragged() && dragged.is_none() {
            dragged = Some((side, response.drag_delta()));
        }
    }
    dragged
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_practice_video_steps_aside_for_the_controls_and_shrinks_when_it_must() {
        let rect = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(pos2(x, y), vec2(w, h));
        let place = |width, pos, screen: Rect, taken: &[Rect]| {
            let room = VideoRoom {
                screen,
                taken: taken.to_vec(),
            };
            let found = mini_place(width, pos, &room);
            if let Some((width, at)) = found {
                let outer = Rect::from_min_size(at, mini_outer(width));
                assert!(screen.expand(0.5).contains_rect(outer), "{outer:?}");
                assert!(
                    taken.iter().all(|r| !r.intersects(outer)),
                    "{outer:?} lies over {taken:?}"
                );
            }
            found
        };
        // A phone: above the bar, and above the drawer pulled up in it, also when it was
        // dragged down there.
        let phone = rect(0.0, 0.0, 390.0, 760.0);
        let (_, shut) = place(200.0, None, phone, &[rect(0.0, 700.0, 390.0, 60.0)]).unwrap();
        let drawer = [rect(0.0, 300.0, 390.0, 460.0)];
        let (width, open) = place(200.0, Some(shut), phone, &drawer).unwrap();
        assert!((width - 200.0).abs() < 0.1 && open.y < shut.y);
        assert!((open.x - shut.x).abs() < 0.1, "straight up");
        // Where it is clear it stays exactly.
        let free = pos2(20.0, 30.0);
        assert_eq!(
            place(200.0, Some(free), phone, &drawer),
            Some((200.0, free))
        );
        // Less room: smaller; none: nowhere.
        let (width, _) = place(320.0, None, phone, &[rect(0.0, 180.0, 390.0, 580.0)]).unwrap();
        assert!((200.0..300.0).contains(&width), "{width}");
        assert_eq!(
            place(320.0, None, phone, &[rect(0.0, 100.0, 390.0, 660.0)]),
            None
        );
        // A phone on its side: beside the floating drawer.
        let side = rect(0.0, 0.0, 844.0, 390.0);
        let (_, at) = place(320.0, None, side, &[rect(430.0, 20.0, 402.0, 358.0)]).unwrap();
        assert!(at.x + mini_outer(320.0).x < 430.0);
    }

    #[test]
    fn the_picture_never_takes_the_room_of_the_controls() {
        // The window lays the controls out first, bottom-up, so the picture is handed the
        // room they leave: at least zero, never the controls' or the frame's room.
        for room in [
            vec2(480.0, 300.0),
            vec2(238.0, 100.0),
            vec2(238.0, 40.0),
            vec2(10.0, 10.0),
            vec2(0.0, 0.0),
            vec2(-5.0, -5.0),
        ] {
            let picture = window_picture_size(room);
            assert!(
                picture.x <= room.x.max(0.0),
                "{picture:?} wider than {room:?}"
            );
            assert!(
                picture.y <= room.y.max(0.0),
                "{picture:?} taller than {room:?}"
            );
            assert!(picture.x >= 0.0 && picture.y >= 0.0, "{picture:?}");
        }
        // The smallest window leaves exactly the smallest picture once its rows and chrome
        // are taken out of the body.
        let body = MIN_SIZE + vec2(0.0, 32.0);
        assert_eq!(window_picture_size(MIN_SIZE), MIN_SIZE);
        assert!(body.y > MIN_SIZE.y);
    }

    /// Runs one frame with `areas` drawn, and asks `tooltip_covers` about `picture`.
    fn covered_by(areas: impl Fn(&egui::Context), picture: Rect) -> bool {
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))),
            ..Default::default()
        };
        let mut covered = None;
        // Two passes: the first measures the areas, the second has their real sizes.
        for _ in 0..2 {
            let mut output = ctx.run_pass(input.clone(), |ctx| {
                areas(ctx);
                covered = Some(tooltip_covers(ctx, picture));
            });
            output.textures_delta.clear();
        }
        covered.unwrap_or(false)
    }

    #[test]
    fn a_tooltip_over_the_picture_hides_the_native_view() {
        let picture = Rect::from_min_size(pos2(100.0, 100.0), vec2(300.0, 200.0));
        // A tooltip over the picture: the video steps aside so the text is readable.
        assert!(covered_by(
            |ctx| {
                egui::Area::new(egui::Id::unique("test tooltip"))
                    .order(egui::Order::Tooltip)
                    .fixed_pos(pos2(120.0, 120.0))
                    .show(ctx, |ui| {
                        ui.set_min_size(vec2(80.0, 30.0));
                        ui.label("tip");
                    });
            },
            picture
        ));
        // Anywhere else: the video stays.
        assert!(!covered_by(
            |ctx| {
                egui::Area::new(egui::Id::unique("elsewhere tooltip"))
                    .order(egui::Order::Tooltip)
                    .fixed_pos(pos2(500.0, 400.0))
                    .show(ctx, |ui| {
                        ui.set_min_size(vec2(80.0, 30.0));
                        ui.label("tip");
                    });
            },
            picture
        ));
        // A window over the picture is not a tooltip; `video_covered` handles those.
        assert!(!covered_by(
            |ctx| {
                egui::Area::new(egui::Id::unique("a window"))
                    .order(egui::Order::Middle)
                    .fixed_pos(pos2(120.0, 120.0))
                    .show(ctx, |ui| {
                        ui.set_min_size(vec2(80.0, 30.0));
                        ui.label("window");
                    });
            },
            picture
        ));
    }

    #[test]
    fn links_of_every_kind_give_the_video_id() {
        for text in [
            "aB3_dE5-gH7",
            "https://www.youtube.com/watch?v=aB3_dE5-gH7",
            "https://www.youtube.com/watch?list=PL1&v=aB3_dE5-gH7&t=42s",
            "https://youtu.be/aB3_dE5-gH7?si=abc",
            "https://www.youtube.com/embed/aB3_dE5-gH7",
            "https://www.youtube.com/shorts/aB3_dE5-gH7",
            "  https://m.youtube.com/watch?v=aB3_dE5-gH7  ",
        ] {
            assert_eq!(video_id(text).as_deref(), Some("aB3_dE5-gH7"), "{text}");
        }
        for text in [
            "",
            "hello",
            "https://example.com/watch?v=short",
            "aB3_dE5-gH<",
        ] {
            assert_eq!(video_id(text), None, "{text}");
        }
    }
}
