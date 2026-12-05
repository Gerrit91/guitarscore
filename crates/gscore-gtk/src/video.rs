//! The YouTube view over the egui Video window (M27, docs/plan-gtk-video.md phase 4).
//!
//! A `WebKitWebView` is a child of the window's `GtkOverlay`, above the `GtkGLArea` that
//! draws egui. The app asks for it through [`gscore_app::VideoPlayer`]: it is moved and
//! sized to the Video window's picture every frame, and its report (ready, state, time,
//! duration, error, rate) is polled on a GLib timeout only while the picture is shown.
//!
//! The page is YouTube's official embedded player (the IFrame Player API), loaded from
//! `http://localhost/` because YouTube refuses embeds without an origin. Nothing is
//! downloaded or re-encoded: YouTube plays the video itself, ads included, and the app
//! drives only play/pause/seek/rate/volume. The page shows "Loading the video…" until
//! the player is ready, and the reason when YouTube refuses or cannot play the video.
//!
//! The view is a GTK overlay above the whole egui drawing, so an egui menu or dialog that
//! opens over the Video window's picture stays behind it (as a browser's video does).
//! Clicking the picture gives YouTube's controls the keyboard; clicking the score returns
//! focus to the GL area, whose click handler takes it (`input.rs`).

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gtk4::glib;
use gtk4::prelude::*;
use webkit6::prelude::*;

use gscore_app::{VideoPlayer, VideoStatus};

/// The page's origin, as YouTube sees it (it refuses embeds without one).
const BASE: &str = "http://localhost/";
/// The status poll: ten times a second, as the app's one-way driver corrects drift.
const POLL: Duration = Duration::from_millis(100);

/// The video view, laid over the egui Video window's picture.
#[derive(Debug)]
pub(crate) struct WebKitVideo {
    inner: Rc<RefCell<Inner>>,
    /// The GL area that takes the keyboard back when the video is hidden while focused.
    focus_back: gtk4::GLArea,
    /// The GLib timeout that polls the page while the picture is shown.
    poll: Option<glib::SourceId>,
}

impl WebKitVideo {
    /// A hidden view in the window's overlay; the app shows it when a video is linked.
    pub(crate) fn new(focus_back: &gtk4::GLArea) -> Self {
        let view = webkit6::WebView::new();
        view.set_halign(gtk4::Align::Start);
        view.set_valign(gtk4::Align::Start);
        view.set_focusable(true);
        view.set_visible(false);
        // A black page, so there is no white flash while the page loads.
        view.set_background_color(&gtk4::gdk::RGBA::new(0.0, 0.0, 0.0, 1.0));
        if let Some(settings) = WebViewExt::settings(&view) {
            // The app's Play is the user gesture; an autoplay policy would otherwise block
            // the programmatic play after a seek.
            settings.set_media_playback_requires_user_gesture(false);
            settings.set_media_playback_allows_inline(true);
            settings.set_enable_media(true);
            settings.set_hardware_acceleration_policy(webkit6::HardwareAccelerationPolicy::Always);
        }
        let inner = Rc::new(RefCell::new(Inner {
            view: view.clone(),
            loaded: None,
            status: VideoStatus::default(),
            placed: None,
            live: false,
        }));
        // A page that cannot load at all (a missing WebKit network process, disk) is one
        // error the app reports once; the recording keeps playing.
        view.connect_load_failed({
            let inner = Rc::downgrade(&inner);
            move |_view, _event, _uri, error| {
                if let Some(inner) = inner.upgrade() {
                    let mut inner = inner.borrow_mut();
                    if inner.live {
                        inner.status.ready = false;
                        inner.status.error = format!("The video page could not load: {error}");
                    }
                }
                false
            }
        });
        Self {
            inner,
            focus_back: focus_back.clone(),
            poll: None,
        }
    }

    /// The GTK widget the window adds to its overlay.
    pub(crate) fn widget(&self) -> webkit6::WebView {
        self.inner.borrow().view.clone()
    }
}

impl VideoPlayer for WebKitVideo {
    fn available(&self) -> bool {
        true
    }

    fn show(&mut self, id: &str, rect: egui::Rect, zoom: f32) {
        if !valid_id(id) {
            self.inner.borrow_mut().status = VideoStatus {
                error: "The video link is not a YouTube video.".to_owned(),
                ..VideoStatus::default()
            };
            return;
        }
        let reload = self.inner.borrow().loaded.as_deref() != Some(id);
        if reload {
            {
                let mut inner = self.inner.borrow_mut();
                inner.loaded = Some(id.to_owned());
                inner.live = true;
                // The last page's report does not describe the new one.
                inner.status = VideoStatus::default();
                inner.placed = None;
            }
            let view = self.widget();
            view.load_html(&page(id), Some(BASE));
        }
        self.place(rect, zoom);
        self.start_poll();
    }

    fn hide(&mut self) {
        self.stop_poll();
        let focused = {
            let mut inner = self.inner.borrow_mut();
            inner.placed = None;
            let focused = inner.view.has_focus();
            inner.view.set_visible(false);
            focused
        };
        if focused {
            // Closing or hiding the video gives the score (and its shortcuts) the keyboard.
            self.focus_back.grab_focus();
        }
    }

    fn remove(&mut self) {
        self.stop_poll();
        let (view, focused, idle) = {
            let mut inner = self.inner.borrow_mut();
            inner.placed = None;
            let focused = inner.view.has_focus();
            inner.view.set_visible(false);
            // Idempotent: the app calls this every frame while no video is linked.
            if inner.loaded.take().is_none() && !inner.live {
                (inner.view.clone(), focused, true)
            } else {
                inner.live = false;
                inner.status = VideoStatus::default();
                (inner.view.clone(), focused, false)
            }
        };
        if focused {
            self.focus_back.grab_focus();
        }
        if !idle {
            // After the borrow: a load signal must not find the state already borrowed.
            view.load_uri("about:blank");
        }
    }

    fn seek(&mut self, micros: i64) {
        let seconds = micros.max(0) as f64 / 1e6;
        self.evaluate(&format!(
            "if (typeof guitarscore === 'object') guitarscore.seek({seconds});"
        ));
    }

    fn call(&mut self, name: &str, args: &[f64]) {
        let script = match name {
            "play" => "if (typeof guitarscore === 'object') guitarscore.play();".to_owned(),
            "pause" => "if (typeof guitarscore === 'object') guitarscore.pause();".to_owned(),
            // YouTube rounds a rate it does not offer; the driver corrects the picture.
            "rate" => {
                let rate = args.first().copied().filter(|rate| rate.is_finite());
                let rate = rate.unwrap_or(1.0).clamp(0.25, 2.0);
                format!("if (typeof guitarscore === 'object') guitarscore.rate({rate});")
            }
            // 0 to 100; 0 mutes.
            "volume" => {
                let volume = args.first().copied().filter(|volume| volume.is_finite());
                let volume = volume.unwrap_or(0.0).clamp(0.0, 100.0);
                format!("if (typeof guitarscore === 'object') guitarscore.volume({volume});")
            }
            _ => return,
        };
        self.evaluate(&script);
    }

    fn status(&mut self) -> VideoStatus {
        self.inner.borrow().status.clone()
    }
}

impl WebKitVideo {
    /// Places the view where the Video window's picture is: `rect` in egui points, with
    /// egui's `zoom` turning them into GTK's logical pixels.
    fn place(&mut self, rect: egui::Rect, zoom: f32) {
        let placement = placement(rect, zoom);
        let mut inner = self.inner.borrow_mut();
        inner.view.set_visible(true);
        if inner.placed == Some(placement) {
            return;
        }
        inner.view.set_margin_start(placement.x);
        inner.view.set_margin_top(placement.y);
        inner
            .view
            .set_size_request(placement.width, placement.height);
        inner.placed = Some(placement);
    }

    /// Runs a command for the page; commands are fire-and-forget and a failure is not a
    /// video error (the page may still be loading, and its own report says why).
    fn evaluate(&self, script: &str) {
        let view = self.inner.borrow().view.clone();
        view.evaluate_javascript(
            script,
            None,
            None,
            gtk4::gio::Cancellable::NONE,
            |_result| {},
        );
    }

    fn start_poll(&mut self) {
        if self.poll.is_some() {
            return;
        }
        poll(&self.inner);
        let inner = Rc::clone(&self.inner);
        self.poll = Some(glib::timeout_add_local(POLL, move || {
            poll(&inner);
            glib::ControlFlow::Continue
        }));
    }

    fn stop_poll(&mut self) {
        if let Some(source) = self.poll.take() {
            source.remove();
        }
    }
}

impl Drop for WebKitVideo {
    fn drop(&mut self) {
        // The timeout holds a clone of the view; without this, a closed window's WebKit
        // process would outlive the app.
        self.stop_poll();
    }
}

/// What the WebKit view keeps between frames (the timeout shares it).
#[derive(Debug)]
struct Inner {
    view: webkit6::WebView,
    /// The video id the page has (a new one loads a new page).
    loaded: Option<String>,
    /// The page's last report.
    status: VideoStatus,
    /// Where the view was last placed, so a still frame does not move it.
    placed: Option<Placement>,
    /// A page is loaded (a failed page's late report must not replace the error).
    live: bool,
}

/// The view's place in the overlay, in GTK's logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Placement {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

/// egui points to GTK logical pixels: the two differ by egui's interface zoom (GTK's own
/// scale factor is applied by GDK to both, so it does not enter here).
fn placement(rect: egui::Rect, zoom: f32) -> Placement {
    let zoom = if zoom.is_finite() && zoom > 0.0 {
        zoom
    } else {
        1.0
    };
    let pixels = |value: f32| -> i32 {
        if !value.is_finite() {
            return 0;
        }
        (value * zoom).round().clamp(0.0, i32::MAX as f32) as i32
    };
    Placement {
        x: pixels(rect.min.x),
        y: pixels(rect.min.y),
        width: pixels(rect.width()).max(1),
        height: pixels(rect.height()).max(1),
    }
}

/// Whether `id` has the form of a YouTube video id (the model validates it too; this keeps
/// a hand-edited state from reaching the page).
fn valid_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// Asks the page for its report and keeps it.
fn poll(inner: &Rc<RefCell<Inner>>) {
    let view = inner.borrow().view.clone();
    let inner = Rc::clone(inner);
    view.evaluate_javascript(
        "typeof guitarscore === 'object' ? guitarscore.report() : ''",
        None,
        None,
        gtk4::gio::Cancellable::NONE,
        move |result| {
            let value = match result {
                Ok(value) => value,
                Err(error) => {
                    let mut inner = inner.borrow_mut();
                    if inner.live && inner.status.error.is_empty() {
                        inner.status.ready = false;
                        inner.status.error = format!("The video player failed: {error}");
                    }
                    return;
                }
            };
            if let Some(status) = parse_report(&value.to_str()) {
                inner.borrow_mut().status = status;
            }
        },
    );
}

/// The page's report, as `report()` writes it.
#[derive(Debug, Default, serde::Deserialize)]
struct Report {
    #[serde(default)]
    ready: bool,
    #[serde(default)]
    state: String,
    /// The position in seconds.
    #[serde(default)]
    time: f64,
    /// The length in seconds.
    #[serde(default)]
    duration: f64,
    #[serde(default)]
    error: String,
    #[serde(default)]
    rate: f64,
}

/// Parses the page's JSON report; `None` while it has not answered yet (an empty string
/// before the page's script is there) or if it is malformed.
fn parse_report(json: &str) -> Option<VideoStatus> {
    let report: Report = serde_json::from_str(json).ok()?;
    Some(VideoStatus {
        ready: report.ready,
        state: if report.state.is_empty() {
            "loading".to_owned()
        } else {
            report.state
        },
        micros: micros(report.time),
        duration_micros: micros(report.duration),
        error: report.error,
        rate: if report.rate.is_finite() && report.rate > 0.0 {
            report.rate
        } else {
            1.0
        },
    })
}

/// Seconds to microseconds, with a hostile (NaN, infinite, negative) value read as 0.
fn micros(seconds: f64) -> i64 {
    if !seconds.is_finite() || seconds <= 0.0 {
        return 0;
    }
    (seconds * 1e6).round().min(i64::MAX as f64) as i64
}

/// The page: YouTube's official IFrame Player API plus the small API the app calls.
fn page(id: &str) -> String {
    let id = serde_json::to_string(id).unwrap_or_else(|_| "\"\"".to_owned());
    format!(
        r#"<!DOCTYPE html><html><head><meta charset="utf-8">
<meta name="referrer" content="strict-origin-when-cross-origin">
<style>
html,body{{margin:0;height:100%;background:#000;overflow:hidden;color:#ddd;
  font:13px system-ui,sans-serif}}
#p{{position:absolute;inset:0;width:100%;height:100%;border:0}}
iframe{{position:absolute;inset:0;width:100%;height:100%;border:0}}
#status{{position:absolute;inset:0;z-index:2;display:flex;align-items:center;
  justify-content:center;box-sizing:border-box;padding:16px;text-align:center;
  background:#000}}
#status.hidden{{display:none}}
</style></head><body>
<div id="p"></div>
<div id="status">Loading the video…</div>
<script>
const VIDEO_ID = {id};
const STATE = {{ "-1": "unstarted", 0: "ended", 1: "playing", 2: "paused",
  3: "buffering", 5: "cued" }};
let player = null;
let ready = false;
let error = "";
const status = document.getElementById("status");
function showStatus(text) {{
  status.textContent = text;
  status.classList.remove("hidden");
}}
function fail(text) {{
  error = text;
  showStatus(text);
}}
function reason(code) {{
  if (code === 2) return "That link is not a valid YouTube video.";
  if (code === 5) return "This system cannot play the video here (HTML5 playback is unavailable).";
  if (code === 100) return "The video is not there (removed or private).";
  if (code === 101 || code === 150)
    return "The video's owner does not allow it to be played on other sites.";
  return "YouTube reported error " + code + ".";
}}
function create() {{
  player = new YT.Player("p", {{
    width: "100%", height: "100%", videoId: VIDEO_ID,
    playerVars: {{ playsinline: 1, rel: 0, modestbranding: 1, autoplay: 0 }},
    events: {{
      onReady: () => {{ ready = true; status.classList.add("hidden"); }},
      onError: (event) => fail(reason(event.data)),
    }},
  }});
}}
window.onYouTubeIframeAPIReady = create;
const api = document.createElement("script");
api.src = "https://www.youtube.com/iframe_api";
api.onerror = () => fail("YouTube could not be reached.");
document.head.append(api);
function report() {{
  let state = "loading";
  let time = 0, duration = 0, rate = 1;
  if (player && typeof player.getPlayerState === "function") {{
    state = STATE[player.getPlayerState()] || "unknown";
    try {{ time = player.getCurrentTime() || 0; }} catch (e) {{}}
    try {{ duration = player.getDuration() || 0; }} catch (e) {{}}
    try {{ rate = player.getPlaybackRate() || 1; }} catch (e) {{}}
  }}
  return JSON.stringify({{ ready: ready, state: state, time: time,
    duration: duration, error: error, rate: rate }});
}}
function play() {{ if (ready) player.playVideo(); }}
function pause() {{ if (ready) player.pauseVideo(); }}
function seek(seconds) {{ if (ready) player.seekTo(Math.max(0, seconds), true); }}
function rate(value) {{
  if (ready && Math.abs(player.getPlaybackRate() - value) > 0.001)
    player.setPlaybackRate(value);
}}
function volume(value) {{
  if (!ready) return;
  if (value <= 0) {{
    if (!player.isMuted()) player.mute();
  }} else {{
    if (player.isMuted()) player.unMute();
    if (Math.abs(player.getVolume() - value) >= 1) player.setVolume(value);
  }}
}}
window.guitarscore = {{ report, play, pause, seek, rate, volume }};
</script>
</body></html>"#
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn egui_points_become_gtk_logical_pixels() {
        let rect = egui::Rect::from_min_size(egui::pos2(10.0, 20.5), egui::vec2(480.0, 270.0));
        assert_eq!(
            placement(rect, 1.0),
            Placement {
                x: 10,
                y: 21,
                width: 480,
                height: 270
            }
        );
        // Interface zoom scales the picture with the interface.
        assert_eq!(
            placement(rect, 1.25),
            Placement {
                x: 13,
                y: 26,
                width: 600,
                height: 338
            }
        );
        // A hostile zoom or rectangle never makes a negative or zero-sized widget.
        assert_eq!(
            placement(
                egui::Rect::from_min_size(egui::pos2(-5.0, 0.0), egui::vec2(0.0, 0.0)),
                f32::NAN
            ),
            Placement {
                x: 0,
                y: 0,
                width: 1,
                height: 1
            }
        );
    }

    #[test]
    fn the_page_report_is_read_and_bounded() {
        let status = parse_report(
            r#"{"ready":true,"state":"playing","time":1.5,"duration":30.25,
               "error":"","rate":1.2}"#,
        )
        .expect("a report");
        assert!(status.ready);
        assert_eq!(status.state, "playing");
        assert_eq!(status.micros, 1_500_000);
        assert_eq!(status.duration_micros, 30_250_000);
        assert_eq!(status.rate, 1.2);
        assert!(status.usable());

        // The page has not run yet: no report, not an error.
        assert_eq!(parse_report(""), None);
        assert_eq!(parse_report("not json"), None);
        let bad =
            parse_report(r#"{"ready":false,"state":"","time":-4,"rate":0}"#).expect("a report");
        assert_eq!(bad.state, "loading");
        assert_eq!(bad.micros, 0);
        assert_eq!(bad.rate, 1.0);
        assert!(!bad.usable());
    }

    #[test]
    fn the_page_uses_the_official_player_and_escapes_the_id() {
        let html = page("aB3_dE5-gH7");
        assert!(html.contains("https://www.youtube.com/iframe_api"));
        assert!(html.contains(r#"const VIDEO_ID = "aB3_dE5-gH7";"#));
        assert!(html.contains("playsinline: 1"));
        assert!(html.contains("rel: 0"));
        assert!(html.contains("Loading the video…"));
        assert!(!valid_id("no<script>"));
        assert!(!valid_id("short"));
    }
}
