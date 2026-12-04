//! A YouTube video linked to a song (M27): File › Play Along › With a YouTube Video… keeps
//! the video's id with the song, beside the sync points, so a song passed on plays along
//! with the same video for anyone who opens it.
//!
//! In the browser the video plays in YouTube's own embedded player (`web/youtube.js`), in
//! a floating Video window that can be moved, resized and hidden; in the desktop app the same
//! player runs in a bundled Chromium (`gscore-web`) drawn in the same window. The score follows
//! the video's clock. Play, Pause, a loop and a click in the score move the video along;
//! the player's own controls move the score; while the video does not play (an ad,
//! buffering) the score waits.

#[cfg(target_arch = "wasm32")]
use egui::Color32;
use egui::{Margin, Pos2, Rect, RichText, Vec2, pos2, vec2};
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
    /// Where the window was last drawn (a click there leaves the sync strip's keys alone).
    pub(super) window: Option<Rect>,
    /// The window was closed: the strip's button shows it again.
    pub(super) hidden: bool,
    /// The link dialog's text, while it is open.
    link_text: Option<String>,
    /// Why the text is not a video, after Link was pressed.
    link_problem: Option<String>,
    /// The field was given the keys (once, when the dialog opened).
    link_focused: bool,
    /// The dialog's start and end fields, and whether they were typed in (then a new link
    /// no longer fills them), with the link text they were last filled from.
    link_start: String,
    link_end: String,
    link_times_typed: bool,
    link_times_from: String,
    /// The clock coupling.
    follow: Follow,
    /// The player: the page's (browser) or the bundled Chromium's (desktop).
    player: player::Player,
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

/// A time as written: `1234`, `1234s`, `20m34s`, `1h2m3s` (YouTube's links) or `20:34`,
/// `1:02:03` (as typed), in whole seconds; `None` for anything else.
fn parse_time(value: &str) -> Option<i64> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    let seconds = if value.contains(':') {
        let mut seconds = 0_i64;
        for (index, part) in value.split(':').enumerate() {
            if index > 2 || part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            seconds = seconds.checked_mul(60)?.checked_add(part.parse().ok()?)?;
        }
        seconds
    } else {
        let mut seconds = 0_i64;
        let mut number = String::new();
        for c in value.chars() {
            if c.is_ascii_digit() {
                number.push(c);
                continue;
            }
            let unit = match c {
                'h' => 3600,
                'm' => 60,
                's' => 1,
                _ => return None,
            };
            seconds = seconds.checked_add(number.parse::<i64>().ok()?.checked_mul(unit)?)?;
            number.clear();
        }
        if !number.is_empty() {
            seconds = seconds.checked_add(number.parse::<i64>().ok()?)?;
        }
        seconds
    };
    // Inside the longest media a song may link (a day).
    (0..86_400).contains(&seconds).then_some(seconds)
}

/// The time a link names with one of `names` (`t=`, `start=`, `end=`), in microseconds.
fn link_time(text: &str, names: &[&str]) -> Option<i64> {
    let query = text.trim().split_once(['?', '#']).map(|(_, rest)| rest)?;
    let value = query.split(['&', '?', '#']).find_map(|pair| {
        let (name, value) = pair.split_once('=')?;
        names.contains(&name).then_some(value)
    })?;
    parse_time(value)
        .filter(|seconds| *seconds > 0)
        .map(|seconds| seconds * 1_000_000)
}

/// Where in the video the link starts, in microseconds: its `t=` or `start=`, as YouTube's
/// "Share › Start at" links carry it. A live concert's video starts the song there.
pub(super) fn video_start(text: &str) -> Option<i64> {
    link_time(text, &["t", "start"])
}

/// Where in the video the link ends (an embed link's `end=`).
pub(super) fn video_end(text: &str) -> Option<i64> {
    link_time(text, &["end"])
}

/// A time in the video for the dialog's fields: `m:ss`, or `h:mm:ss` from an hour on.
fn time_text(micros: i64) -> String {
    let seconds = micros / 1_000_000;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// A field's time: empty is none; otherwise it must read.
fn field_time(text: &str) -> Result<Option<i64>, ()> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    parse_time(text)
        .map(|seconds| Some(seconds * 1_000_000))
        .ok_or(())
}

impl GuitarScoreApp {
    /// The open song's video, if it links one and play along is on.
    pub(super) fn linked_video(&self) -> Option<(String, MediaState)> {
        let tab = self.tabs.get(self.active)?;
        let state = MediaState::of_song(tab.document.song())?;
        match &state.source {
            Some(MediaSource::YouTube { video, .. }) if state.enabled => {
                Some((video.clone(), state))
            }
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
    /// A linked video comes back with its link and times, to change them.
    pub(super) fn ask_for_video(&mut self) {
        let Some(document) = self.document() else {
            return;
        };
        let linked = MediaState::of_song(document.song()).and_then(|state| state.source);
        let view = &mut self.video;
        view.link_problem = None;
        view.link_focused = false;
        view.link_times_typed = false;
        view.link_start.clear();
        view.link_end.clear();
        let text = match linked {
            Some(MediaSource::YouTube { video, start, end }) => {
                view.link_start = start.map(time_text).unwrap_or_default();
                view.link_end = end.map(time_text).unwrap_or_default();
                view.link_times_typed = true;
                format!("https://youtu.be/{video}")
            }
            _ => String::new(),
        };
        view.link_times_from = text.clone();
        view.link_text = Some(text);
    }

    /// Links the video `id` to the open song (one undo step), keeping its sync points, and
    /// shows it.
    fn link_video(&mut self, id: String, (start, end): (Option<i64>, Option<i64>)) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let mut state = MediaState::of_song(tab.document.song()).unwrap_or_default();
        state.source = Some(MediaSource::YouTube {
            video: id,
            start,
            end,
        });
        // A link into the video (a live concert's song): the song's first bar is there,
        // unless the song is synced already.
        if let Some(start) = start
            && state.points.is_empty()
        {
            state.points.push(super::media::MediaPoint {
                measure: 0,
                beat: 0,
                occurrence: 0,
                media_micros: start,
                auto: false,
            });
        }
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
        let mut pos = Some(style::centered_window_pos(ctx, vec2(440.0, 200.0)));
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
                        // A new link fills the times from its own (`t=`, `end=`) until they
                        // are typed in.
                        let view = &mut self.video;
                        if !view.link_times_typed && text != view.link_times_from {
                            view.link_start = video_start(&text).map(time_text).unwrap_or_default();
                            view.link_end = video_end(&text).map(time_text).unwrap_or_default();
                            view.link_times_from.clone_from(&text);
                        }
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            for (label, value, tip) in [
                                (
                                    "Song starts at",
                                    &mut view.link_start,
                                    "Where the song starts in the video (m:ss or h:mm:ss): for \
                                     one song of a concert's video. Its first bar is pinned \
                                     there while the song has no sync points; the strip shows \
                                     from there. Empty: the video's start",
                                ),
                                (
                                    "ends at",
                                    &mut view.link_end,
                                    "Where the song ends in the video; the strip shows up to \
                                     there. Empty: where the song's last bar ends",
                                ),
                            ] {
                                ui.label(label);
                                let field = ui
                                    .add(
                                        egui::TextEdit::singleline(value)
                                            .hint_text("0:00")
                                            .desired_width(64.0),
                                    )
                                    .on_hover_text(tip);
                                if field.changed() {
                                    view.link_times_typed = true;
                                }
                                if field.has_focus()
                                    && ui.input(|input| input.key_pressed(egui::Key::Enter))
                                {
                                    link = true;
                                }
                            }
                        });
                        if let Some(problem) = &self.video.link_problem {
                            ui.colored_label(ui.visuals().error_fg_color, problem);
                        }
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(if cfg!(target_arch = "wasm32") {
                                "YouTube plays the video in its own player, ads included \
                                 (none with YouTube Premium in this browser)."
                            } else {
                                "YouTube plays the video in its own player, ads included \
                                 (none with YouTube Premium: File › Play Along › Sign In to \
                                 YouTube…)."
                            })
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
            let times = (
                field_time(&self.video.link_start),
                field_time(&self.video.link_end),
            );
            match (video_id(&text), times) {
                (None, _) => {
                    self.video.link_problem = Some("That is not a YouTube video link.".to_owned());
                }
                (Some(_), (Err(()), _) | (_, Err(()))) => {
                    self.video.link_problem =
                        Some("A time reads as m:ss or h:mm:ss (or is left empty).".to_owned());
                }
                (Some(_), (Ok(Some(start)), Ok(Some(end)))) if end <= start => {
                    self.video.link_problem =
                        Some("The song has to end after it starts.".to_owned());
                }
                (Some(id), (Ok(start), Ok(end))) => {
                    self.link_video(id, (start, end));
                    return;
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
        if linked.is_none() && self.video.player.signing_in() {
            // Signing in to YouTube without a video linked: the window shows the site.
            if !self.video.hidden {
                let _ = self.video_window(ctx, None);
            }
            if self.video.hidden {
                self.video.player.remove();
            }
            return;
        }
        let Some((id, state)) = linked else {
            self.video.player.remove();
            self.video.follow = Follow::default();
            return;
        };
        // The player changes outside egui (its time, an ad, its own buttons): look again
        // ten times a second.
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
        let picture = if self.video.hidden {
            None
        } else {
            self.video_window(ctx, Some(&id))
        };
        match picture {
            #[cfg(target_arch = "wasm32")]
            Some(rect) => self.video.player.show(&id, rect, ctx.zoom_factor()),
            #[cfg(not(target_arch = "wasm32"))]
            Some(_) => {}
            None => self.video.player.hide(),
        }
        self.follow_video(ctx, &state);
    }

    /// Opens YouTube's own page in the Video window, to sign in there (with YouTube
    /// Premium the videos play without ads).
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn sign_in_to_youtube(&mut self) {
        self.video.hidden = false;
        self.video.player.sign_in();
    }

    /// The window around the picture; returns where the picture goes (none: closed now).
    /// The desktop's player draws video `id` there itself.
    fn video_window(&mut self, ctx: &egui::Context, id: Option<&str>) -> Option<Rect> {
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
        let video = &mut self.video;
        #[cfg(target_arch = "wasm32")]
        let _ = id;
        let shown = egui::Window::new(title)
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
                #[cfg(target_arch = "wasm32")]
                ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
                #[cfg(not(target_arch = "wasm32"))]
                video.player.show(ui, id, rect);
                picture = Some(rect);
            });
        video.window = shown.map(|shown| shown.response.rect);
        video.pos = moved;
        if let Some(rect) = picture {
            video.size = Some(rect.size());
        }
        if closed {
            video.hidden = true;
            video.window = None;
            return None;
        }
        picture
    }
}

/// The score following the video's clock (the browser's player and the desktop's alike).
mod follow {
    use gscore_play::PlayState;

    use super::super::GuitarScoreApp;
    use super::super::media::MediaState;
    use super::player;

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
    /// A video paused this close to the score's time plays on from where it is when Play
    /// is pressed: a seek would make YouTube load again (a break before it is heard).
    const IN_PLACE_MICROS: i64 = 150_000;

    /// Whether Play goes on with the video where it is (no seek, the score not held): it
    /// is paused within [`IN_PLACE_MICROS`] of the score's time.
    pub(super) fn plays_in_place(video_micros: i64, score_micros: i64, video_plays: bool) -> bool {
        !video_plays && (video_micros - score_micros).abs() <= IN_PLACE_MICROS
    }

    /// What the player says.
    #[derive(Debug, Clone, Default)]
    pub(in super::super) struct Status {
        pub(super) ready: bool,
        pub(super) state: String,
        pub(super) micros: i64,
        pub(super) duration_micros: i64,
        pub(super) error: String,
        pub(super) rate: f32,
    }

    /// The coupling's memory between frames.
    #[derive(Debug, Default)]
    pub(in super::super) struct Follow {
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
        /// Playing started from a spot chosen on the strip: the spot goes along with the
        /// video, and stays where the video paused.
        spot_running: bool,
        /// The video's length, once known (for the strip).
        pub(super) duration_micros: i64,
        /// The player's problem, reported once.
        reported: String,
    }

    impl GuitarScoreApp {
        /// The score and the video kept together: see the module's top.
        pub(super) fn follow_video(&mut self, ctx: &egui::Context, state: &MediaState) {
            let now = ctx.input(|input| input.time);
            let status = self.video.player.status();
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
            self.video.player.call("volume", &[volume]);
            let speed = self.playback.speed();
            self.video.player.call("rate", &[f64::from(speed)]);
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
            // A place chosen on the strip (to pin a bar there): the video stays there while
            // a bar is chosen in the score.
            let spot = self.recording_spot();
            let spot_chosen = spot.is_some();
            let app_state = self.playback.state();
            // Stopped: the spot ends (Play then starts from the score's cursor again).
            if app_state == PlayState::Stopped
                && matches!(
                    self.video.follow.last_state,
                    Some(PlayState::Playing | PlayState::Paused)
                )
            {
                self.recording.view.spot = None;
                self.video.follow.spot_running = false;
            }
            // Play pressed with a spot chosen (playback started at its time, see
            // `spot_tick`): the spot goes along with the video.
            if spot.is_some()
                && app_state == PlayState::Playing
                && self.video.follow.last_state != Some(PlayState::Playing)
                && !self.video.follow.held
            {
                self.video.follow.spot_running = true;
            }
            // While it runs, the spot is the video's time; paused, it stays where the video
            // stopped.
            if self.video.follow.spot_running
                && let Some((_, at)) = self.recording.view.spot.as_mut()
            {
                match (app_state, status.state.as_str()) {
                    (PlayState::Playing, "playing") => *at = status.micros,
                    (PlayState::Paused, "paused") if !self.video.follow.held => {
                        *at = status.micros;
                        self.video.follow.spot_running = false;
                    }
                    _ => {}
                }
            }
            let tick = self.playback.position();
            let score = sequence.tempo.micros_at(tick) as i64 - lead;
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
                    if started
                        && !follow.held
                        && !jumped
                        && plays_in_place(status.micros, score, video_plays)
                    {
                        // Paused here (Play pressed again): it plays on at once. The score
                        // is silent with a video; the drift check keeps them together.
                        self.video.player.call("play", &[]);
                        follow.moved_at = now;
                        return;
                    }
                    if (started && !follow.held) || jumped {
                        // Play pressed in the app, a loop or a click: the video goes where
                        // the score is, and the score waits until it is heard from there.
                        self.video.player.seek(score);
                        follow.moved_at = now;
                        follow.held = true;
                        follow.start_at = Some(score);
                        self.video.player.call("play", &[]);
                        let _ = self.playback.play_pause(&song, None);
                        return;
                    }
                    if follow.held {
                        // Play pressed again while waiting: the video is asked again.
                        follow.held = false;
                        follow.start_at = None;
                        self.video.player.call("play", &[]);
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
                            player::log(&format!(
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
                                player::log(&format!(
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
                        self.video.player.call("pause", &[]);
                    }
                    // Paused, the video shows where a click put the score (stopped, the
                    // position reads the song's start: Play sends the video along).
                    if jumped && app_state == PlayState::Paused && !spot_chosen {
                        self.video.player.seek(score);
                        follow.moved_at = now;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
use follow::plays_in_place;
use follow::{Follow, Status};

#[cfg(target_arch = "wasm32")]
mod player {
    //! The page's player (`globalThis.guitarscoreVideo`, `web/youtube.js`), in an element
    //! laid over the app's canvas where the floating Video window has its room.

    use egui::Rect;
    use js_sys::{Array, Function, Reflect};
    use wasm_bindgen::{JsCast, JsValue};

    use super::Status;

    /// The page's player (it keeps its own state).
    #[derive(Debug, Default)]
    pub(in super::super) struct Player;

    fn page_player() -> Option<JsValue> {
        let video = Reflect::get(&js_sys::global(), &"guitarscoreVideo".into()).ok()?;
        video.is_object().then_some(video)
    }

    fn js_call(name: &str, args: &[JsValue]) -> Option<JsValue> {
        let video = page_player()?;
        let function = Reflect::get(&video, &name.into())
            .ok()?
            .dyn_into::<Function>()
            .ok()?;
        let args: Array = args.iter().collect();
        function.apply(&video, &args).ok()
    }

    impl Player {
        /// Shows video `id` where `rect` is (in egui points, `zoom` to CSS pixels).
        pub(in super::super) fn show(&mut self, id: &str, rect: Rect, zoom: f32) {
            let css = |value: f32| JsValue::from_f64(f64::from(value * zoom));
            let _ = js_call(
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

        pub(in super::super) fn hide(&mut self) {
            let _ = js_call("hide", &[]);
        }

        pub(in super::super) fn remove(&mut self) {
            let _ = js_call("remove", &[]);
        }

        /// `play`, `pause`, `rate` or `volume` with its numbers.
        pub(in super::super) fn call(&mut self, name: &str, args: &[f64]) {
            let args: Vec<JsValue> = args.iter().map(|arg| JsValue::from_f64(*arg)).collect();
            let _ = js_call(name, &args);
        }

        /// Moves the video to `micros` into it.
        pub(in super::super) fn seek(&mut self, micros: i64) {
            self.call("seek", &[micros.max(0) as f64 / 1e6]);
        }

        pub(in super::super) fn status(&mut self) -> Status {
            let fields = js_call("status", &[])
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
    }

    /// A line in the browser's console (the waits for the video, for counting ads).
    pub(in super::super) fn log(text: &str) {
        web_sys::console::log_1(&JsValue::from_str(&format!("GuitarScore: {text}")));
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[path = "media_video_desktop.rs"]
mod player;

impl GuitarScoreApp {
    /// Moves the video to `micros` without moving the score (a strip click where no sync
    /// points say which bar plays).
    pub(super) fn show_video_at(&mut self, micros: i64) {
        self.video.player.seek(micros);
    }

    /// The video's length, once its player knows it (the strip's timeline).
    /// The video's length as its player would report it (tests have no player).
    #[cfg(test)]
    pub(super) fn set_video_length_for_test(&mut self, micros: i64) {
        self.video.follow.duration_micros = micros;
    }

    pub(super) fn video_length_micros(&self) -> Option<i64> {
        let micros = self.video.follow.duration_micros;
        (micros > 0).then_some(micros)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_again_goes_on_where_the_paused_video_is() {
        // Paused at the score's time (to a status line's delay): no seek, no wait.
        assert!(plays_in_place(10_000_000, 10_100_000, false));
        // Somewhere else, or still playing: the video is sent where the score is.
        assert!(!plays_in_place(10_000_000, 12_000_000, false));
        assert!(!plays_in_place(10_000_000, 10_000_000, true));
    }

    #[test]
    fn typed_times_and_their_text() {
        for (text, seconds) in [
            ("20:34", 1234),
            ("1:02:03", 3723),
            ("95", 95),
            ("1m35s", 95),
            ("0:00", 0),
        ] {
            assert_eq!(parse_time(text), Some(seconds), "{text}");
        }
        for text in ["", "1:", ":30", "1:2:3:4", "abc", "-5", "99999999"] {
            assert_eq!(parse_time(text), None, "{text}");
        }
        assert_eq!(time_text(95_000_000), "1:35");
        assert_eq!(time_text(3_723_000_000), "1:02:03");
        assert_eq!(field_time(""), Ok(None));
        assert_eq!(field_time("x"), Err(()));
        assert_eq!(
            video_end("https://www.youtube.com/embed/aB3_dE5-gH7?start=60&end=300"),
            Some(300_000_000)
        );
    }

    #[test]
    fn a_links_start_time_is_read_in_every_spelling() {
        for (text, seconds) in [
            ("https://youtu.be/aB3_dE5-gH7?t=1234", 1234),
            ("https://youtu.be/aB3_dE5-gH7?si=x&t=1234s", 1234),
            ("https://www.youtube.com/watch?v=aB3_dE5-gH7&t=20m34s", 1234),
            ("https://www.youtube.com/watch?v=aB3_dE5-gH7&t=1h2m3s", 3723),
            ("https://www.youtube.com/embed/aB3_dE5-gH7?start=95", 95),
            ("https://www.youtube.com/watch?v=aB3_dE5-gH7#t=1m", 60),
        ] {
            assert_eq!(video_start(text), Some(seconds * 1_000_000), "{text}");
        }
        for text in [
            "https://www.youtube.com/watch?v=aB3_dE5-gH7",
            "https://youtu.be/aB3_dE5-gH7?t=0",
            "https://youtu.be/aB3_dE5-gH7?t=abc",
            "https://youtu.be/aB3_dE5-gH7?t=99999999999999999999",
            "aB3_dE5-gH7",
        ] {
            assert_eq!(video_start(text), None, "{text}");
        }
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
