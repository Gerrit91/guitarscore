//! The desktop's player: YouTube's embedded player in a page of the bundled Chromium
//! (`gscore-web`), drawn in the floating Video window like the browser build's, and
//! taking the pointer and, once clicked, the keys from it (YouTube's own buttons, an ad's
//! Skip, the sign-in form).
//!
//! The page is the browser build's player (`web/youtube.js`) served from
//! `http://127.0.0.1:<port>/`: YouTube refuses to play an embed whose page has no web
//! address (its "error 153"), and a local address is one. The page says its status in its
//! console ten times a second; the app runs the player's calls in it.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

use egui::{Color32, ColorImage, Rect, Sense, TextureHandle, TextureOptions};
use gscore_web::{Button, Key, Modifiers, WebView};
use serde_json::Value;

use super::Status;

/// YouTube's player, shared with the browser build.
const PLAYER_JS: &str = include_str!("../../../../web/youtube.js");

/// The player fills the page and follows its size; the video id comes from the address
/// (`?v=`) or from the app later.
const PAGE: &str = r#"<!DOCTYPE html>
<html><head><meta charset="utf-8"><title>Video</title>
<meta name="referrer" content="strict-origin-when-cross-origin">
<style>html,body{margin:0;height:100%;background:#000;overflow:hidden}</style>
</head><body>
<script>/*PLAYER*/</script>
<script>
let current = new URLSearchParams(location.search).get("v");
const fit = () => {
  if (current) guitarscoreVideo.show(current, 0, 0, innerWidth, innerHeight);
};
globalThis.guitarscoreDesktop = {
  load(id) {
    current = id;
    fit();
  },
};
addEventListener("resize", fit);
fit();
setInterval(() => {
  console.log(STATUS + JSON.stringify(guitarscoreVideo.status()));
}, 100);
</script>
</body></html>
"#;

/// The start of the page's status lines.
const STATUS: &str = "gscore-status ";

/// The sites the page may go to besides itself: YouTube's (the embedded player, its own
/// site to sign in) and Google's sign-in. Nothing a song file says changes them: a file
/// gives only a video id (`media.rs` checks its form, and [`valid_id`] again here).
const SITES: &[&str] = &["youtube.com", "youtube-nocookie.com", "google.com"];

/// YouTube's own page, to sign in there.
const YOUTUBE: &str = "https://www.youtube.com/";

/// The calls the page's player takes.
const PLAYER_CALLS: &[&str] = &["play", "pause", "seek", "rate", "volume", "hide", "remove"];

/// The page, once opened, and what was last asked of it.
#[derive(Default)]
pub(in super::super) struct Player {
    view: Option<WebView>,
    /// The local page's address, once served.
    page: Option<String>,
    /// Why the player could not be opened (it is not tried again).
    failed: Option<String>,
    /// The video in the page.
    shown: Option<String>,
    /// The video the window is to show (the page gets it back after a sign-in).
    wanted: Option<String>,
    /// The page shows YouTube's own site (to sign in) until the window is closed: the
    /// video is left alone meanwhile.
    signing_in: bool,
    /// The page is not seen (the window is closed).
    hidden: bool,
    /// The picture has the keys.
    focused: bool,
    status: Status,
    texture: Option<TextureHandle>,
    /// The paint the texture shows.
    painted: u64,
}

impl std::fmt::Debug for Player {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Player")
            .field("open", &self.view.is_some())
            .field("failed", &self.failed)
            .field("shown", &self.shown)
            .field("signing_in", &self.signing_in)
            .finish_non_exhaustive()
    }
}

impl Player {
    /// Opens the page (the first time), at `size` points.
    fn open(&mut self, url_of: impl FnOnce(&str) -> String, size: (u32, u32), scale: f32) {
        if self.view.is_some() || self.failed.is_some() {
            return;
        }
        let opened = serve_page().and_then(|page| {
            let url = url_of(&page);
            self.page = Some(page);
            // Its cookies (a YouTube sign-in) are kept with the app's settings.
            let cache = gscore_session::default_config_dir().map(|dir| dir.join("video"));
            WebView::open(&url, SITES, size, scale, cache.as_deref())
        });
        match opened {
            Ok(view) => {
                log::info!(target: "gscore_app::video", "the video player opened");
                self.view = Some(view);
            }
            Err(error) => {
                log::warn!(target: "gscore_app::video", "{error}");
                self.status.error = error.clone();
                self.failed = Some(error);
            }
        }
    }

    /// Draws video `id` (or the sign-in page, or none: black) in `rect` of `ui`, and gives the page the
    /// pointer and keys meant for it.
    pub(in super::super) fn show(&mut self, ui: &mut egui::Ui, id: Option<&str>, rect: Rect) {
        let ctx = ui.ctx().clone();
        gscore_web::pump();
        let scale = ctx.pixels_per_point();
        let size = (
            rect.width().round().max(1.0) as u32,
            rect.height().round().max(1.0) as u32,
        );
        let id = id.filter(|id| valid_id(id));
        if let Some(id) = id {
            self.wanted = Some(id.to_owned());
            if self.view.is_none() && self.failed.is_none() {
                self.open(|page| format!("{page}?v={id}"), size, scale);
                self.shown = Some(id.to_owned());
            }
        }
        let response = ui.interact(
            rect,
            ui.scope_id().with("video picture"),
            Sense::click_and_drag(),
        );
        let Some(view) = &self.view else {
            ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
            return;
        };
        if self.hidden {
            self.hidden = false;
            view.set_hidden(false);
        }
        view.resize(size, scale);
        if let Some(id) = id
            && !self.signing_in
            && self.shown.as_deref() != Some(id)
        {
            view.run_script(&format!("globalThis.guitarscoreDesktop?.load({id:?})"));
            self.shown = Some(id.to_owned());
        }
        self.take_console();
        self.paint(ui, rect);
        self.forward_input(ui, &response, rect);
        // A playing video is drawn as it changes (Chromium paints up to 60 times a second;
        // a still page needs a look now and then for the pointer and the player's bar).
        let frame = if self.status.state == "playing" {
            16
        } else {
            50
        };
        ctx.request_repaint_after(std::time::Duration::from_millis(frame));
    }

    /// The page's console lines: its status, and the rest to the log.
    fn take_console(&mut self) {
        let Some(view) = &self.view else {
            return;
        };
        for line in view.take_console() {
            match line.strip_prefix(STATUS) {
                Some(json) if !self.signing_in => {
                    if let Ok(Value::Array(fields)) = serde_json::from_str(json) {
                        self.status = status_of(&fields);
                    }
                }
                Some(_) => {}
                None => log::debug!(target: "gscore_app::video", "page: {line}"),
            }
        }
    }

    /// The page's last picture in `rect`.
    fn paint(&mut self, ui: &egui::Ui, rect: Rect) {
        let Some(view) = &self.view else {
            return;
        };
        let picture = view.picture();
        if picture.serial != self.painted && picture.width > 0 && picture.height > 0 {
            self.painted = picture.serial;
            if picture.rgba.len() == picture.width * picture.height * 4 {
                let image = ColorImage::from_rgba_premultiplied(
                    [picture.width, picture.height],
                    &picture.rgba,
                );
                match &mut self.texture {
                    Some(texture) => texture.set(image, TextureOptions::LINEAR),
                    None => {
                        self.texture = Some(ui.ctx().load_texture(
                            "video",
                            image,
                            TextureOptions::LINEAR,
                        ));
                    }
                }
            }
        }
        let painter = ui.painter();
        painter.rect_filled(rect, 0.0, Color32::BLACK);
        if let Some(texture) = &self.texture {
            let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            painter.image(texture.id(), rect, uv, Color32::WHITE);
        }
    }

    /// The pointer over the picture, and the keys while it has them, go to the page.
    fn forward_input(&mut self, ui: &egui::Ui, response: &egui::Response, rect: Rect) {
        let Some(view) = &self.view else {
            return;
        };
        // The keys go to the page only to fill in YouTube's sign-in form: with the player,
        // they stay the app's (Space, T and the sync strip's keys while the video plays).
        if self.signing_in && (response.clicked() || response.drag_started()) {
            response.request_focus();
        }
        if !self.signing_in && response.has_focus() {
            response.surrender_focus();
        }
        let focused = response.has_focus() && self.signing_in;
        if focused {
            // Tab and the arrows stay in the page.
            ui.memory_mut(|memory| {
                memory.set_focus_lock_filter(
                    response.id,
                    egui::EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: false,
                    },
                );
            });
        }
        if focused != self.focused {
            self.focused = focused;
            view.focus(focused);
        }
        let hovered = response.hovered() || response.is_pointer_button_down_on();
        let local = |pos: egui::Pos2| {
            (
                (pos.x - rect.left()).round() as i32,
                (pos.y - rect.top()).round() as i32,
            )
        };
        let events = ui.input(|input| input.events.clone());
        for event in events {
            match event {
                egui::Event::PointerMoved(pos) if hovered => view.pointer_moved(local(pos), false),
                egui::Event::PointerGone => view.pointer_moved((0, 0), true),
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    ..
                } if hovered || !pressed => {
                    let button = match button {
                        egui::PointerButton::Primary => Button::Left,
                        egui::PointerButton::Secondary => Button::Right,
                        egui::PointerButton::Middle => Button::Middle,
                        _ => continue,
                    };
                    if rect.contains(pos) || !pressed {
                        view.click(local(pos), button, !pressed, 1);
                    }
                }
                egui::Event::MouseWheel { unit, delta, .. } if hovered => {
                    let step = match unit {
                        egui::MouseWheelUnit::Point => 1.0,
                        egui::MouseWheelUnit::Line => 40.0,
                        egui::MouseWheelUnit::Page => rect.height(),
                    };
                    if let Some(pos) = response.hover_pos() {
                        view.wheel(
                            local(pos),
                            ((delta.x * step) as i32, (delta.y * step) as i32),
                        );
                    }
                }
                egui::Event::Text(text) | egui::Event::Paste(text) if focused => {
                    view.type_text(&text);
                }
                egui::Event::Key {
                    key,
                    pressed,
                    modifiers,
                    ..
                } if focused => {
                    if let Some(key) = key_of(key) {
                        let modifiers = Modifiers {
                            shift: modifiers.shift,
                            ctrl: modifiers.command,
                            alt: modifiers.alt,
                        };
                        view.key(key, !pressed, modifiers);
                    }
                }
                _ => {}
            }
        }
    }

    /// The window is closed: the video pauses and the page stops painting.
    pub(in super::super) fn hide(&mut self) {
        gscore_web::pump();
        if let Some(view) = &self.view
            && !self.hidden
        {
            self.hidden = true;
            if self.signing_in {
                // Closing the window ends the sign-in: the player comes back.
                self.signing_in = false;
                self.shown = self.wanted.clone();
                if let Some(page) = &self.page {
                    let id = self.wanted.as_deref().unwrap_or_default();
                    view.load(&format!("{page}?v={id}"));
                }
            } else {
                view.run_script("globalThis.guitarscoreVideo?.hide()");
            }
            view.set_hidden(true);
        }
    }

    /// No video any more: the page goes (and Chromium with it, until the next).
    pub(in super::super) fn remove(&mut self) {
        gscore_web::pump();
        if self.view.take().is_some() {
            self.shown = None;
            self.wanted = None;
            self.signing_in = false;
            self.hidden = false;
            self.status = Status::default();
            self.texture = None;
        }
    }

    /// The window shows YouTube's own site, to sign in there.
    pub(in super::super) fn signing_in(&self) -> bool {
        self.signing_in
    }

    /// Opens YouTube's own site in the window, to sign in there.
    pub(in super::super) fn sign_in(&mut self) {
        self.open(|_| YOUTUBE.to_owned(), (480, 270), 1.0);
        if let Some(view) = &self.view {
            view.load(YOUTUBE);
            self.signing_in = true;
            self.shown = None;
            self.status.ready = false;
        }
    }

    /// `play`, `pause`, `rate` or `volume` with its numbers.
    pub(in super::super) fn call(&mut self, name: &str, args: &[f64]) {
        if self.signing_in {
            return;
        }
        if let (Some(view), Some(script)) = (&self.view, player_script(name, args)) {
            view.run_script(&script);
        }
    }

    /// Moves the video to `micros` into it.
    pub(in super::super) fn seek(&mut self, micros: i64) {
        self.call("seek", &[micros.max(0) as f64 / 1e6]);
    }

    pub(in super::super) fn status(&mut self) -> Status {
        self.take_console();
        self.status.clone()
    }
}

/// What the page's status line says: `[ready, state, seconds, duration, error, speed]`.
fn status_of(fields: &[Value]) -> Status {
    let number = |index: usize| fields.get(index).and_then(Value::as_f64).unwrap_or(0.0);
    let text = |index: usize| {
        fields
            .get(index)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    Status {
        ready: fields.first().and_then(Value::as_bool).unwrap_or(false),
        state: text(1),
        micros: (number(2) * 1e6) as i64,
        duration_micros: (number(3) * 1e6) as i64,
        error: text(4),
        rate: number(5) as f32,
    }
}

/// The script that makes the page's player do `name` (`None`: not a player call). The
/// arguments are numbers, so nothing but them reaches the page.
fn player_script(name: &str, args: &[f64]) -> Option<String> {
    if !PLAYER_CALLS.contains(&name) {
        return None;
    }
    let args: Vec<String> = args
        .iter()
        .filter(|arg| arg.is_finite())
        .map(f64::to_string)
        .collect();
    Some(format!(
        "globalThis.guitarscoreVideo && guitarscoreVideo.{name}({})",
        args.join(",")
    ))
}

/// A YouTube video id: 11 characters of `A-Z a-z 0-9 - _` (it is written into a script).
fn valid_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// The page's key for an egui key (the ones a form and the player need).
fn key_of(key: egui::Key) -> Option<Key> {
    use egui::Key as K;
    Some(match key {
        K::Backspace => Key::Backspace,
        K::Tab => Key::Tab,
        K::Enter => Key::Enter,
        K::Escape => Key::Escape,
        K::Space => Key::Space,
        K::PageUp => Key::PageUp,
        K::PageDown => Key::PageDown,
        K::End => Key::End,
        K::Home => Key::Home,
        K::ArrowLeft => Key::Left,
        K::ArrowUp => Key::Up,
        K::ArrowRight => Key::Right,
        K::ArrowDown => Key::Down,
        K::Delete => Key::Delete,
        other => {
            let name = other.name();
            let mut chars = name.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) if c.is_ascii_alphanumeric() => Key::Char(c),
                _ => return None,
            }
        }
    })
}

/// Serves the page at a free local port; returns its address.
fn serve_page() -> Result<String, String> {
    let listener =
        TcpListener::bind("127.0.0.1:0").map_err(|e| format!("no local address: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("no local address: {e}"))?
        .port();
    let page = PAGE
        .replace("/*PLAYER*/", PLAYER_JS)
        .replace("STATUS +", &format!("{STATUS:?} +"));
    std::thread::Builder::new()
        .name("video page".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                answer(stream, &page);
            }
        })
        .map_err(|e| format!("the video page could not be served: {e}"))?;
    Ok(format!("http://127.0.0.1:{port}/"))
}

/// Answers one request: the page for `/`, nothing else.
fn answer(mut stream: TcpStream, page: &str) {
    // The request's head, which may come in pieces (read to its blank line): a socket
    // closed with a request part unread is reset, and the answer lost.
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(2)));
    let mut request = Vec::new();
    let mut chunk = [0_u8; 1024];
    while request.len() < 8192 && !request.windows(4).any(|w| w == b"\r\n\r\n") {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(read) => request.extend_from_slice(chunk.get(..read).unwrap_or_default()),
        }
    }
    let head = String::from_utf8_lossy(&request);
    let path = head.split_whitespace().nth(1).unwrap_or("");
    let response = if path == "/" || path.starts_with("/?") {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\n\
             Content-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{page}",
            page.len()
        )
    } else {
        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned()
    };
    let _ = stream.write_all(response.as_bytes());
}

/// A line in the app's log (the waits for the video, for counting ads).
pub(in super::super) fn log(text: &str) {
    log::info!(target: "gscore_app::video", "{text}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_player_calls_with_numbers_reach_the_page() {
        assert_eq!(
            player_script("seek", &[12.5]).as_deref(),
            Some("globalThis.guitarscoreVideo && guitarscoreVideo.seek(12.5)")
        );
        assert_eq!(
            player_script("play", &[]).as_deref(),
            Some("globalThis.guitarscoreVideo && guitarscoreVideo.play()")
        );
        assert_eq!(player_script("eval", &[1.0]), None);
        assert_eq!(
            player_script("volume", &[f64::NAN]).as_deref(),
            Some("globalThis.guitarscoreVideo && guitarscoreVideo.volume()")
        );
    }

    #[test]
    fn only_video_ids_are_loaded() {
        assert!(valid_id("aB3_dE5-gH7"));
        assert!(!valid_id("aB3\");x(\""));
        assert!(!valid_id(""));
    }

    #[test]
    fn the_pages_status_is_read() {
        let fields = serde_json::json!([true, "playing", 12.5, 200.0, "", 0.75]);
        let status = status_of(fields.as_array().unwrap());
        assert!(status.ready);
        assert_eq!(status.state, "playing");
        assert_eq!(status.micros, 12_500_000);
        assert_eq!(status.duration_micros, 200_000_000);
        assert!((status.rate - 0.75).abs() < 1e-6);
    }

    #[test]
    fn keys_a_form_needs_reach_the_page() {
        assert_eq!(key_of(egui::Key::Enter), Some(Key::Enter));
        assert_eq!(key_of(egui::Key::A), Some(Key::Char('A')));
        assert_eq!(key_of(egui::Key::Num5), Some(Key::Char('5')));
        assert_eq!(key_of(egui::Key::F5), None);
    }

    #[test]
    fn the_page_is_served_and_nothing_else() {
        let address = serve_page().unwrap();
        let get = |path: &str| {
            let mut stream =
                TcpStream::connect(address.trim_start_matches("http://").trim_end_matches('/'))
                    .unwrap();
            write!(stream, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
            let mut text = String::new();
            stream.read_to_string(&mut text).unwrap();
            text
        };
        let page = get("/?v=aB3_dE5-gH7");
        assert!(page.starts_with("HTTP/1.1 200"));
        assert!(
            page.contains("globalThis.guitarscoreVideo = {"),
            "the player is inlined"
        );
        assert!(
            page.contains("console.log(\"gscore-status \" +"),
            "it says its status"
        );
        assert!(get("/secret").starts_with("HTTP/1.1 404"));
    }
}
