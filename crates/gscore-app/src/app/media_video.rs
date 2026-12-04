//! A YouTube video linked to a song (M27): File › Link a YouTube Video… keeps the video's
//! id with the song, beside the sync points, so a song passed on plays along with the same
//! video for anyone who opens it.
//!
//! In the browser the video plays in YouTube's own embedded player (`web/youtube.js`), in
//! a floating Video window that can be moved, resized and hidden; the score follows the
//! video's clock. Play, Pause, a loop and a click in the score move the video along; the
//! player's own controls move the score; while the video does not play (an ad, buffering)
//! the score waits. The desktop app has no player for it yet: there the strip says so.

use egui::{Color32, Margin, Pos2, Rect, RichText, Vec2, pos2, vec2};
use gscore_edit::Command;

use super::GuitarScoreApp;
use super::media::{MediaSource, MediaState};
use super::style;

/// The Video window's first size (its picture, 16:9, under the title bar).
const FIRST_SIZE: Vec2 = vec2(480.0, 270.0);
/// The smallest picture.
const MIN_SIZE: Vec2 = vec2(240.0, 135.0);

/// The Video window and the link dialog.
#[derive(Debug, Default)]
pub(super) struct VideoView {
    /// The window's top left corner (set once it is first shown).
    pos: Option<Pos2>,
    /// The picture's size, as dragged.
    size: Option<Vec2>,
    /// The window was closed: the strip's button shows it again.
    pub(super) hidden: bool,
    /// The link dialog's text, while it is open.
    link_text: Option<String>,
    /// Why the text is not a video, after Link was pressed.
    link_problem: Option<String>,
    /// The field was given the keys (once, when the dialog opened).
    link_focused: bool,
    /// The clock coupling (browser).
    #[cfg(target_arch = "wasm32")]
    follow: browser::Follow,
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
    pub(super) fn linked_video(&self) -> Option<(String, MediaState)> {
        let tab = self.tabs.get(self.active)?;
        let state = MediaState::of_song(tab.document.song())?;
        match &state.source {
            Some(MediaSource::YouTube { video }) if state.enabled => Some((video.clone(), state)),
            _ => None,
        }
    }

    /// Whether the open song links a YouTube video (play along on or off).
    pub(super) fn links_video(&self) -> bool {
        self.tabs
            .get(self.active)
            .and_then(|tab| MediaState::of_song(tab.document.song()))
            .is_some_and(|state| matches!(state.source, Some(MediaSource::YouTube { .. })))
    }

    /// Opens the dialog that asks for the video's link.
    pub(super) fn ask_for_video(&mut self) {
        if self.document().is_some() {
            self.video.link_text = Some(String::new());
            self.video.link_problem = None;
            self.video.link_focused = false;
        }
    }

    /// Links the video `id` to the open song (one undo step), keeping its sync points, and
    /// shows it.
    fn link_video(&mut self, id: String) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let mut state = MediaState::of_song(tab.document.song()).unwrap_or_default();
        state.source = Some(MediaSource::YouTube { video: id });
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
    pub(super) fn show_video_link_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut text) = self.video.link_text.take() else {
            return;
        };
        let title = "Link a YouTube Video";
        let mut close = false;
        let mut link = false;
        let mut pos = Some(style::centered_window_pos(ctx, vec2(440.0, 160.0)));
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
                        ui.set_width(420.0);
                        ui.label(
                            "Paste the video's link. The song keeps it with its sync points, \
                             so it plays along with the same video wherever it is opened.",
                        );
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
                        if let Some(problem) = &self.video.link_problem {
                            ui.colored_label(ui.visuals().error_fg_color, problem);
                        }
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(
                                "YouTube plays the video in its own player, ads included \
                                 (none with YouTube Premium in this browser).",
                            )
                            .weak()
                            .small(),
                        );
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
        if link {
            match video_id(&text) {
                Some(id) => {
                    self.link_video(id);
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

    /// The floating Video window and the score following the video, once a frame (after
    /// the other windows).
    pub(super) fn show_video(&mut self, ctx: &egui::Context) {
        let linked = self.linked_video();
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (linked, ctx);
        #[cfg(target_arch = "wasm32")]
        {
            let Some((id, state)) = linked else {
                browser::remove();
                self.video.follow = browser::Follow::default();
                return;
            };
            // The player changes outside egui (its time, an ad, its own buttons): look again
            // ten times a second.
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            let picture = if self.video.hidden {
                None
            } else {
                self.video_window(ctx)
            };
            match picture {
                Some(rect) => browser::show(&id, rect, ctx.zoom_factor()),
                None => browser::hide(),
            }
            self.follow_video(ctx, &state);
        }
    }

    /// The window around the picture; returns where the picture goes (none: closed now).
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    fn video_window(&mut self, ctx: &egui::Context) -> Option<Rect> {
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
        egui::Window::new(title)
            .title_bar(false)
            .collapsible(false)
            .resizable(true)
            .min_size(MIN_SIZE)
            .default_size(size)
            .current_pos(pos)
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                if style::window_title_bar(ui, title, &mut moved) {
                    closed = true;
                }
                let room = ui.available_size().max(MIN_SIZE);
                let (rect, _) = ui.allocate_exact_size(room, egui::Sense::hover());
                ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
                picture = Some(rect);
            });
        self.video.pos = moved;
        if let Some(rect) = picture {
            self.video.size = Some(rect.size());
        }
        if closed {
            self.video.hidden = true;
            return None;
        }
        picture
    }
}

#[cfg(target_arch = "wasm32")]
mod browser {
    //! The page's player (`globalThis.guitarscoreVideo`, `web/youtube.js`) and the score
    //! following its clock.

    use egui::Rect;
    use gscore_play::PlayState;
    use js_sys::{Array, Function, Reflect};
    use wasm_bindgen::{JsCast, JsValue};

    use super::super::GuitarScoreApp;
    use super::super::media::MediaState;

    /// The score is moved to the video when they are further apart than this.
    const DRIFT_MICROS: i64 = 120_000;
    /// A score that moved this much more (or less) than its clock between two frames
    /// jumped (a loop, a click): the video follows it.
    const JUMP_MICROS: i64 = 400_000;
    /// After the video is moved, its reported time settles for this long (seconds): the
    /// score is not moved to it meanwhile.
    const SETTLE: f64 = 1.2;
    /// The video sent somewhere plays from there once its time is this close to it (its
    /// time may still be the old one for a moment).
    const ARRIVED_MICROS: i64 = 1_000_000;

    /// What the player says.
    struct Status {
        ready: bool,
        state: String,
        micros: i64,
        duration_micros: i64,
        error: String,
        rate: f32,
    }

    /// The coupling's memory between frames.
    #[derive(Debug, Default)]
    pub(super) struct Follow {
        /// The score's media time and the egui time at the last frame.
        last: Option<(i64, f64)>,
        /// The score's state at the last frame.
        last_state: Option<PlayState>,
        /// The score was paused because the video did not play (an ad, buffering, the
        /// player's own pause): it plays on when the video does.
        held: bool,
        /// When the video was last moved (egui time).
        moved_at: f64,
        /// When the score began to wait for the video.
        held_at: f64,
        /// The video was just moved to this time (on Play, a loop, a click) and the score
        /// waits for it to play from there: YouTube takes a moment before it is heard, and
        /// the score starting at once would run ahead of it.
        start_at: Option<i64>,
        /// The video's length, once known (for the strip).
        pub(super) duration_micros: i64,
        /// The player's problem, reported once.
        reported: String,
    }

    fn player() -> Option<JsValue> {
        let video = Reflect::get(&js_sys::global(), &"guitarscoreVideo".into()).ok()?;
        video.is_object().then_some(video)
    }

    fn call(name: &str, args: &[JsValue]) -> Option<JsValue> {
        let video = player()?;
        let function = Reflect::get(&video, &name.into())
            .ok()?
            .dyn_into::<Function>()
            .ok()?;
        let args: Array = args.iter().collect();
        function.apply(&video, &args).ok()
    }

    pub(super) fn show(id: &str, rect: Rect, zoom: f32) {
        let css = |value: f32| JsValue::from_f64(f64::from(value * zoom));
        let _ = call(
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

    pub(super) fn hide() {
        let _ = call("hide", &[]);
    }

    pub(super) fn remove() {
        let _ = call("remove", &[]);
    }

    fn status() -> Status {
        let fields = call("status", &[])
            .map(|value| Array::from(&value))
            .unwrap_or_default();
        let number = |index: u32| fields.get(index).as_f64().unwrap_or(0.0);
        Status {
            ready: fields.get(0).as_bool().unwrap_or(false),
            state: fields.get(1).as_string().unwrap_or_default(),
            micros: (number(2) * 1e6) as i64,
            duration_micros: (number(3) * 1e6) as i64,
            error: fields.get(4).as_string().unwrap_or_default(),
            rate: number(5) as f32,
        }
    }

    /// A line in the browser's console (the waits for the video, for counting ads).
    fn log(text: &str) {
        web_sys::console::log_1(&JsValue::from_str(&format!("GuitarScore: {text}")));
    }

    fn seek(micros: i64) {
        let _ = call("seek", &[JsValue::from_f64(micros.max(0) as f64 / 1e6)]);
    }

    impl GuitarScoreApp {
        /// The score and the video kept together: see the module's top.
        pub(super) fn follow_video(&mut self, ctx: &egui::Context, state: &MediaState) {
            let now = ctx.input(|input| input.time);
            let status = status();
            if !status.error.is_empty() && status.error != self.video.follow.reported {
                self.video.follow.reported = status.error.clone();
                self.notice = Some(format!("The video does not play: {}.", status.error));
            }
            if status.duration_micros > 0 {
                self.video.follow.duration_micros = status.duration_micros;
            }
            // Heard: the video, or the song's tracks with the video silent.
            let volume = if state.muted {
                0.0
            } else {
                f64::from(state.volume) * 100.0
            };
            let _ = call("volume", &[JsValue::from_f64(volume)]);
            let speed = self.playback.speed();
            let _ = call("rate", &[JsValue::from_f64(f64::from(speed))]);
            if !status.ready {
                return;
            }
            // YouTube plays only the speeds it offers: the score takes the one it plays.
            if status.state == "playing" && (status.rate - speed).abs() > 0.01 && status.rate > 0.0
            {
                let _ = self.playback.set_speed(status.rate);
            }
            let Some(song) = self.document().map(|document| document.song().clone()) else {
                return;
            };
            let Some(sequence) = self.playback.sequence().cloned() else {
                return;
            };
            let lead = state.lead() as i64;
            let tick = self.playback.position();
            let score = sequence.tempo.micros_at(tick) as i64 - lead;
            let app_state = self.playback.state();
            let follow = &mut self.video.follow;
            let started =
                app_state == PlayState::Playing && follow.last_state != Some(PlayState::Playing);
            let jumped = follow.last.is_some_and(|(micros, at)| {
                let expected = ((now - at) * 1e6 * f64::from(speed)) as i64;
                let moved = score - micros;
                let expected = if app_state == PlayState::Playing {
                    expected
                } else {
                    0
                };
                (moved - expected).abs() > JUMP_MICROS
            });
            follow.last = Some((score, now));
            follow.last_state = Some(app_state);
            let video_plays = status.state == "playing";
            match app_state {
                PlayState::Playing => {
                    if (started && !follow.held) || jumped {
                        // Play pressed in the app, a loop or a click: the video goes where
                        // the score is, and the score waits until it is heard from there.
                        seek(score);
                        follow.moved_at = now;
                        follow.held = true;
                        follow.start_at = Some(score);
                        let _ = call("play", &[]);
                        let _ = self.playback.play_pause(&song, None);
                        return;
                    }
                    if follow.held {
                        // Play pressed again while waiting: the video is asked again.
                        follow.held = false;
                        follow.start_at = None;
                        let _ = call("play", &[]);
                        return;
                    }
                    if score < 0 {
                        // Bars before the video starts: it waits at its start.
                        return;
                    }
                    if !video_plays {
                        if now - follow.moved_at > SETTLE {
                            // An ad, buffering, or the player's own pause: the score waits.
                            follow.held = true;
                            follow.start_at = None;
                            follow.held_at = now;
                            log(&format!(
                                "the score waits for the video (it is {}, at {:.1} s)",
                                status.state,
                                status.micros as f64 / 1e6
                            ));
                            let _ = self.playback.play_pause(&song, None);
                        }
                        return;
                    }
                    if now - follow.moved_at > SETTLE
                        && (status.micros - score).abs() > DRIFT_MICROS
                    {
                        let target = sequence
                            .tempo
                            .tick_at(u64::try_from(status.micros + lead).unwrap_or(0));
                        let _ = self.playback.seek_tick(target);
                        self.video.follow.last = Some((status.micros, now));
                    }
                }
                PlayState::Paused | PlayState::Stopped => {
                    if follow.held {
                        // Held for the video: it plays (from where it was sent), so does
                        // the score, from the video's own time.
                        let arrived = follow
                            .start_at
                            .is_none_or(|at| (status.micros - at).abs() < ARRIVED_MICROS);
                        if video_plays && arrived {
                            if follow.start_at.take().is_none() {
                                log(&format!(
                                    "the video plays again after {:.1} s",
                                    now - follow.held_at
                                ));
                            }
                            let target = sequence
                                .tempo
                                .tick_at(u64::try_from(status.micros + lead).unwrap_or(0));
                            let _ = self.playback.seek_tick(target);
                            let _ = self.playback.play_pause(&song, None);
                            let follow = &mut self.video.follow;
                            follow.last_state = Some(PlayState::Playing);
                            follow.last = Some((status.micros, now));
                            follow.held = false;
                        }
                        return;
                    }
                    if video_plays {
                        // The app paused or stopped: so does the video.
                        let _ = call("pause", &[]);
                    }
                    // Paused, the video shows where a click put the score (stopped, the
                    // position reads the song's start: Play sends the video along).
                    if jumped && app_state == PlayState::Paused {
                        seek(score);
                        follow.moved_at = now;
                    }
                }
            }
        }
    }
}

impl GuitarScoreApp {
    /// The video's length, once its player knows it (the strip's timeline).
    pub(super) fn video_length_micros(&self) -> Option<i64> {
        #[cfg(target_arch = "wasm32")]
        let micros = self.video.follow.duration_micros;
        #[cfg(not(target_arch = "wasm32"))]
        let micros = 0;
        (micros > 0).then_some(micros)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
