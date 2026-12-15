//! The Windows and macOS video player: the system web view as a child of eframe's window.
//!
//! WebView2 (Windows) and WKWebView (macOS) show YouTube's own player, exactly as the GTK
//! host does on Linux (`gscore-gtk`): the same [`youtube_page`](super::video_page) and the
//! same one-way rule in `media_video` (the recording drives the picture; the picture never
//! drives the score). The view is a native child window/subview, so it sits above egui's
//! drawing like the browser's iframe and is placed every frame at the Video window's
//! picture, in physical pixels.
//!
//! wry is used only here: on Linux its backend is WebKitGTK 4.1 on GTK 3, while the Linux
//! host is GTK 4 + WebKitGTK 6.0 (`docs/milestones/m27-plan-gtk-video.md`). When the system web
//! view cannot be created (Windows without the WebView2 Runtime), no player is installed and the
//! Video window says so; the recording or the song's tracks keep playing.
//!
//! While the picture steps aside (a window or a tooltip covers it, or the window was
//! closed) the page stays loaded and playing: the view is parked past the window's left
//! edge instead of being hidden, because WebView2 and WKWebView pause a hidden page.

#![cfg(any(target_os = "windows", target_os = "macos"))]

use std::borrow::Cow;
use std::cell::RefCell;
use std::fmt;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};

use egui::Rect;
use raw_window_handle::HasWindowHandle;

use super::video_page::{parse_report, valid_video_id, youtube_page};
use super::video_placement::{Placement, parked, physical};
use super::video_player::{VideoPlayer, VideoStatus};

/// The page's own address. It is served by the custom protocol below, which gives the page
/// a real origin. `load_html` would leave it on `about:blank`, an opaque origin YouTube
/// refuses.
///
/// wry's WebView2 backend serves a custom protocol from `http://<protocol>.localhost`, but
/// only rewrites the scheme for a URL given to the builder; `WebView::load_url` passes the
/// URL to WebView2 unchanged (a custom scheme it cannot navigate, which leaves the blank
/// black page in place). So Windows asks for the workaround address itself, while macOS
/// (WKWebView) uses the scheme directly.
#[cfg(target_os = "windows")]
const PAGE_URL: &str = "http://guitarscore.localhost/";
#[cfg(target_os = "macos")]
const PAGE_URL: &str = "guitarscore://localhost/";

/// How long the page gets to answer after `show` loads it. The page posts its first report
/// as soon as its script runs, with no network needed, so no report at all means its
/// navigation failed; the app then says so and falls back to the recording or the song
/// instead of leaving a silent black picture.
const PAGE_LOAD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// A black page while no video is linked; the view starts hidden.
const BLANK: &str = "<!DOCTYPE html><html><body style=\"margin:0;background:#000\"></body></html>";

/// Builds the player for an eframe window, or `None` when the system has no usable web
/// view. A failure is logged and leaves the Video window's notice in place.
pub fn desktop_video_player<W: HasWindowHandle>(parent: &W) -> Option<Box<dyn VideoPlayer>> {
    match WebViewVideo::new(parent) {
        Ok(video) => Some(Box::new(video)),
        Err(error) => {
            log::warn!("video: {error}");
            None
        }
    }
}

/// The system web view showing one linked YouTube video.
pub(crate) struct WebViewVideo {
    web: wry::WebView,
    /// Kept alive with the view: dropping a `WebContext` takes some actions away on macOS.
    _context: wry::WebContext,
    /// The page's last pushed report (the page's IPC handler writes it).
    status: Rc<RefCell<VideoStatus>>,
    /// Whether the page sent any report since the current video was loaded (a page that
    /// never answers means its navigation failed).
    reported: Rc<std::cell::Cell<bool>>,
    /// When the current page was asked to load, for [`PAGE_LOAD_TIMEOUT`].
    loading_since: Option<crate::Instant>,
    /// The HTML the custom protocol serves; `show` writes the new video's page here.
    page: Arc<Mutex<String>>,
    /// The video id the page has (a new one loads a new page).
    loaded: Option<String>,
    /// Where the view was last placed, so a still frame does not move it.
    placed: Option<Placement>,
    /// `false` while the view is hidden (the window is closed or another window covers it).
    visible: bool,
    /// The window's physical pixels per egui point (native scale times the interface zoom).
    pixels_per_point: f32,
}

impl WebViewVideo {
    fn new<W: HasWindowHandle>(parent: &W) -> Result<Self, String> {
        let status = Rc::new(RefCell::new(VideoStatus::default()));
        let handler_status = Rc::clone(&status);
        let reported = Rc::new(std::cell::Cell::new(false));
        let handler_reported = Rc::clone(&reported);
        let page = Arc::new(Mutex::new(BLANK.to_owned()));
        let handler_page = Arc::clone(&page);
        let mut context = wry::WebContext::new(data_directory());
        // A broken window handle must not take the app down: wry documents a panic there.
        let built = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            wry::WebViewBuilder::new_with_web_context(&mut context)
                .with_html(BLANK)
                .with_visible(false)
                .with_focused(false)
                .with_custom_protocol("guitarscore".to_owned(), move |_id, _request| {
                    log::debug!(target: "gscore_app::video", "serving the video page");
                    let html = handler_page
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .clone();
                    wry::http::Response::builder()
                        .header("Content-Type", "text/html; charset=utf-8")
                        .body(Cow::Owned(html.into_bytes()))
                        .unwrap_or_else(|_| wry::http::Response::new(Cow::Owned(Vec::new())))
                })
                .with_ipc_handler(move |request: wry::http::Request<String>| {
                    if let Some(report) = parse_report(request.body())
                        && let Ok(mut status) = handler_status.try_borrow_mut()
                    {
                        handler_reported.set(true);
                        *status = report;
                    }
                })
                .with_on_page_load_handler(|event, url| {
                    let event = match event {
                        wry::PageLoadEvent::Started => "started",
                        wry::PageLoadEvent::Finished => "finished",
                    };
                    log::info!(target: "gscore_app::video", "web view page {event}: {url}");
                })
                .build_as_child(parent)
        }));
        let web = match built {
            Ok(Ok(web)) => web,
            Ok(Err(error)) => {
                return Err(format!("cannot create the system web view: {error}"));
            }
            Err(_) => {
                return Err("the system web view panicked while it was created".to_owned());
            }
        };
        log::info!(target: "gscore_app::video", "system web view created");
        Ok(Self {
            web,
            _context: context,
            status,
            reported,
            loading_since: None,
            page,
            loaded: None,
            placed: None,
            visible: false,
            pixels_per_point: 1.0,
        })
    }

    /// Places the view at the Video window's picture, in physical pixels.
    fn place(&mut self, rect: Rect) {
        self.place_at(physical(rect, self.pixels_per_point));
    }

    /// Places the view at `placement`.
    fn place_at(&mut self, placement: Placement) {
        if self.placed == Some(placement) {
            return;
        }
        let bounds = wry::Rect {
            position: wry::dpi::PhysicalPosition::new(placement.x, placement.y).into(),
            size: wry::dpi::PhysicalSize::new(placement.width, placement.height).into(),
        };
        if let Err(error) = self.web.set_bounds(bounds) {
            log::warn!(target: "gscore_app::video", "cannot place the web view: {error}");
        }
        self.placed = Some(placement);
    }

    /// Moves the view past the window's left edge, at its last size, without hiding it:
    /// a hidden system web view is a hidden page, and YouTube then pauses its sound.
    fn park(&mut self) {
        self.place_at(parked(self.placed));
    }

    /// Runs a page command; a failure is not a video error (the page may still be loading,
    /// and its own report says why).
    fn evaluate(&self, script: &str) {
        if let Err(error) = self.web.evaluate_script(script) {
            log::debug!("video: cannot run the page script: {error}");
        }
    }

    /// Records an error for the app to show once; the recording or the song keeps playing.
    fn error(&self, message: String) {
        if let Ok(mut status) = self.status.try_borrow_mut() {
            status.ready = false;
            status.error = message;
        }
    }
}

impl VideoPlayer for WebViewVideo {
    fn available(&self) -> bool {
        true
    }

    fn set_pixels_per_point(&mut self, pixels_per_point: f32) {
        if pixels_per_point.is_finite() && pixels_per_point > 0.0 {
            self.pixels_per_point = pixels_per_point;
        }
    }

    fn show(&mut self, id: &str, rect: Rect, _zoom: f32) {
        if !valid_video_id(id) {
            if let Ok(mut status) = self.status.try_borrow_mut() {
                *status = VideoStatus {
                    error: "The video link is not a YouTube video.".to_owned(),
                    ..VideoStatus::default()
                };
            }
            return;
        }
        if self.loaded.as_deref() != Some(id) {
            self.loaded = Some(id.to_owned());
            if let Ok(mut status) = self.status.try_borrow_mut() {
                *status = VideoStatus::default();
            }
            self.reported.set(false);
            self.loading_since = Some(crate::Instant::now());
            self.placed = None;
            *self.page.lock().unwrap_or_else(PoisonError::into_inner) = youtube_page(id);
            // The query changes the URL (a same-URL navigation may be ignored); the custom
            // protocol serves the page for any path.
            let url = format!("{PAGE_URL}?video={id}");
            log::info!(target: "gscore_app::video", "loading the video page: {url}");
            if let Err(error) = self.web.load_url(&url) {
                self.error(format!("The video page could not load: {error}"));
            }
        }
        // A page that reported an error is parked so the Video window's own message shows
        // instead of a black native rectangle on top of it.
        let failed = self
            .status
            .try_borrow()
            .is_ok_and(|status| !status.error.is_empty());
        if failed {
            self.park();
        } else {
            self.place(rect);
        }
        if !self.visible {
            self.visible = true;
            if let Err(error) = self.web.set_visible(true) {
                log::debug!("video: cannot show the web view: {error}");
            }
            self.evaluate("if (typeof guitarscore === 'object') guitarscore.poll(true);");
        }
    }

    fn hide(&mut self) {
        if !self.visible {
            return;
        }
        self.visible = false;
        // The page is kept loaded and playing (a hidden web view pauses its sound); only
        // the picture goes out of the window.
        self.park();
        self.evaluate("if (typeof guitarscore === 'object') guitarscore.poll(false);");
    }

    fn remove(&mut self) {
        self.hide();
        if self.loaded.take().is_some() {
            self.reported.set(false);
            self.loading_since = None;
            if let Ok(mut status) = self.status.try_borrow_mut() {
                *status = VideoStatus::default();
            }
            // Unloads the page, so its sound cannot linger after the link is removed.
            if let Err(error) = self.web.load_url("about:blank") {
                log::debug!("video: cannot unload the web view: {error}");
            }
            // Nothing is left to keep running; release the parked view now.
            if let Err(error) = self.web.set_visible(false) {
                log::debug!("video: cannot hide the web view: {error}");
            }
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
        // A re-entrant IPC callback could hold the mutable borrow for a moment; an
        // unreachable report is the loading state, never a panic.
        let mut status = self
            .status
            .try_borrow()
            .map(|status| status.clone())
            .unwrap_or_default();
        // The page posts at once once its script runs. No report after the timeout means
        // its navigation failed (a scheme the host cannot serve, a broken web view): say so
        // so the app falls back to the recording or the song instead of a silent black
        // picture.
        if !self.reported.get()
            && status.error.is_empty()
            && self
                .loading_since
                .is_some_and(|since| since.elapsed() >= PAGE_LOAD_TIMEOUT)
        {
            status.error = "The video page did not start: the web view never answered. \
                 See Help › Show app logs…."
                .to_owned();
            log::warn!(target: "gscore_app::video", "{}", status.error);
            if let Ok(mut stored) = self.status.try_borrow_mut() {
                stored.error = status.error.clone();
            }
        }
        status
    }
}

impl fmt::Debug for WebViewVideo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebViewVideo")
            .field("loaded", &self.loaded)
            .field("visible", &self.visible)
            .field("pixels_per_point", &self.pixels_per_point)
            .finish_non_exhaustive()
    }
}

/// Where WebView2/WKWebView keep their data, so a song's links and YouTube's own state
/// survive a restart. A read-only or isolated config directory falls back to the system's
/// temporary directory (WebView2 must have somewhere writable).
fn data_directory() -> Option<PathBuf> {
    let config = gscore_session::default_config_dir().map(|dir| dir.join("webview"));
    let temp = std::env::temp_dir().join("guitarscore-webview");
    config
        .into_iter()
        .chain(std::iter::once(temp))
        .find(|dir| std::fs::create_dir_all(dir).is_ok())
}
